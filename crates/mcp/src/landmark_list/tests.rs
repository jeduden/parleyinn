use std::cell::Cell;
use std::rc::Rc;

use administration::quarantine::Selector;
use ingest::landmark::{MOST_CHARACTERS, MOST_NAMES};
use record::event::{EventKind, Provenance};
use record::id::AddressRange;
use record::recall_result;
use serde_json::json;

use super::*;
use crate::Note;
use crate::tests::erasure_calls::quarantine_what;
use crate::tests::recall_calls::{Fixed, bound, fixture_of, lines, recording, run_name, tool};
use crate::tests::unread_calls::unread_by;
use crate::tests::{Fixture, envelope_of, refusal};

/// A record of these closed spans, newest first, whatever the store holds.
struct Spans(Vec<ClosedSpan>);

impl Landmarks for Spans {
    fn deadline(&self) -> Box<dyn Fn() -> bool> {
        Box::new(|| false)
    }

    fn read(
        &self,
        (_, writers): (&Store, &BTreeSet<WriterId>),
        from: Option<Address>,
        quarantine: &Quarantine<'_>,
        take: &mut dyn FnMut(ClosedSpan) -> bool,
        _passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError> {
        let in_scope: Vec<_> = self
            .0
            .iter()
            .filter(|s| writers.contains(&s.writer))
            .collect();
        let holds = |s: &&ClosedSpan, a: Address| (s.writer, s.from) == (a.writer, a.seq);
        let first = match from {
            Some(from) => in_scope.iter().position(|s| holds(s, from)),
            None => Some(0),
        };
        for span in &in_scope[first.ok_or(LandmarksError::NoSuchSpan)?..] {
            let mut span = (*span).clone();
            // The headline's errors tell a quarantine reached the reader.
            span.headline.errors =
                u64::from(quarantine.set().names(Address::new(span.writer, span.from)));
            if !take(span) {
                break;
            }
        }

        Ok(())
    }
}

/// A record that hands over its spans whatever writers are in scope.
struct Unscoped(Vec<ClosedSpan>);

impl Landmarks for Unscoped {
    fn deadline(&self) -> Box<dyn Fn() -> bool> {
        Box::new(|| false)
    }

    fn read(
        &self,
        _record: (&Store, &BTreeSet<WriterId>),
        _from: Option<Address>,
        _quarantine: &Quarantine<'_>,
        take: &mut dyn FnMut(ClosedSpan) -> bool,
        _passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError> {
        assert!(self.0.iter().cloned().all(take));

        Ok(())
    }
}

/// A record whose read fails so.
struct Failing(fn() -> LandmarksError);

impl Landmarks for Failing {
    fn deadline(&self) -> Box<dyn Fn() -> bool> {
        Box::new(|| false)
    }

    fn read(
        &self,
        _record: (&Store, &BTreeSet<WriterId>),
        _from: Option<Address>,
        _quarantine: &Quarantine<'_>,
        _take: &mut dyn FnMut(ClosedSpan) -> bool,
        _passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError> {
        Err((self.0)())
    }
}

/// A record whose deadline passes as soon as it starts, and that counts
/// the deadlines started.
struct Late(Rc<Cell<u32>>);

impl Landmarks for Late {
    fn deadline(&self) -> Box<dyn Fn() -> bool> {
        self.0.set(self.0.get() + 1);
        Box::new(|| true)
    }

    fn read(
        &self,
        _record: (&Store, &BTreeSet<WriterId>),
        _from: Option<Address>,
        _quarantine: &Quarantine<'_>,
        _take: &mut dyn FnMut(ClosedSpan) -> bool,
        passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError> {
        assert!(passed(), "the call's own deadline reaches the reader");

        Err(LandmarksError::TimedOut)
    }
}

/// The closed span of event `seq` of `writer`, calling `tools`.
fn span(writer: WriterId, seq: u64, tools: Vec<(String, u64)>) -> ClosedSpan {
    let seq = Seq::new(seq).unwrap();
    let tools = Names {
        shown: tools,
        left_out: 0,
    };

    ClosedSpan {
        writer,
        from: seq,
        to: seq,
        headline: StructuralHeadline {
            tools,
            ..StructuralHeadline::default()
        },
    }
}

fn landmarks(result: &Value) -> Vec<Value> {
    let envelope = envelope_of(result);
    assert_eq!(envelope["items"], json!([]));
    envelope["structural"]["landmarks"]
        .as_array()
        .unwrap()
        .clone()
}

fn ranges(result: &Value) -> Vec<String> {
    let of = |l: &Value| l["address_range"].as_str().unwrap().to_owned();
    landmarks(result).iter().map(of).collect()
}

/// A server of `f` whose record holds a closed span for each of `seqs`.
fn server_of(f: &Fixture, seqs: &[u64]) -> Server {
    let writer = f.ingested.writer;
    let spans = seqs
        .iter()
        .map(|n| span(writer, *n, vec![("Bash".to_owned(), 2)]));

    f.server().with_landmarks(Box::new(Spans(spans.collect())))
}

#[test]
fn the_landmarks_in_scope_are_listed_under_the_structural_mark() {
    let f = fixture_of(&lines(3, 5));
    let mut server = server_of(&f, &[2, 1]).with_runs(Box::new(Fixed(run_name(&f))));

    let result = bound(&mut server, "landmark_list", json!({}));

    let listed = landmarks(&result);
    let writer = f.ingested.writer;
    assert_eq!(
        listed[0],
        json!({
            "address_range": shown_range((f.ingested.room, writer, None), Seq::new(2).unwrap(), Seq::new(2).unwrap()),
            "run": "current", "turns": null, "events": {}, "tools": {"Bash": 2},
            "other_tools": 0, "files": [], "other_files": 0, "errors": 0, "purged": 0,
        })
    );
    assert_eq!(listed.len(), 2);
    assert_eq!(server.take_notes(), []);
}

#[test]
fn another_run_s_landmarks_come_with_scope_room_alone_and_say_so() {
    let f = fixture_of(&lines(3, 5));
    let mut server = server_of(&f, &[1]).with_runs(Box::new(Fixed("another".to_owned())));

    let own = bound(&mut server, "landmark_list", json!({}));
    let room = bound(&mut server, "landmark_list", json!({"scope": "room"}));

    assert_eq!(landmarks(&own), Vec::<Value>::new());
    assert_eq!(landmarks(&room)[0]["run"], "other");
}

/// SEC-31: a recorded result names each event its landmarks come from,
/// though the writer has a label, which only its node could resolve.
#[test]
fn a_recorded_result_names_the_range_of_each_landmark() {
    let f = fixture_of(&lines(3, 5));
    let writer = f.ingested.writer;
    let mut of_two = span(writer, 1, Vec::new());
    (of_two.to, of_two.headline.purged) = (Seq::new(2).unwrap(), 1);
    let spans = Spans(vec![of_two]);
    let mut server = recording(&f).with_landmarks(Box::new(spans));

    let result = tool(&mut server, "landmark_list", json!({"scope": "room"}));

    let line = json!({"message": {"content": [{"content": result["content"]}]}}).to_string();
    let named = recall_result::named_events(&Provenance::Mcp("parinn".to_owned()), &line);
    let [named] = named.as_slice() else {
        panic!("{named:?}");
    };
    let range = AddressRange {
        first: Address::new(writer, Seq::FIRST),
        last: Seq::new(2).unwrap(),
    };
    assert_eq!(
        (named.range, named.purged, named.recalled),
        (range, 1, true)
    );
}

#[test]
fn a_tier_no_landmark_has_lists_none_and_the_finest_lists_all() {
    let f = fixture_of(&lines(3, 5));
    let mut server = server_of(&f, &[1]);

    for (tier, want) in [("T0", 1), ("t0", 1), ("T1", 0)] {
        let arguments = json!({"scope": "room", "tier": tier});
        let result = tool(&mut server, "landmark_list", arguments);

        assert_eq!(landmarks(&result).len(), want, "{tier}");
    }
    for refused in ["T", "0"].map(|c| c.repeat(17)) {
        let result = tool(&mut server, "landmark_list", json!({"tier": refused}));
        assert_eq!(refusal(&result), BAD_TIER);
    }
}

/// LMK-04: what reads the landmarks is told the node's quarantine set.
#[test]
fn the_reader_is_given_the_quarantine_set() {
    let f = fixture_of(&lines(3, 5));
    let seq = Seq::new(1).unwrap();
    quarantine_what(
        &f,
        Selector::Range {
            writer: f.ingested.writer,
            first: seq,
            last: seq,
        },
    );

    let result = tool(
        &mut server_of(&f, &[2, 1]),
        "landmark_list",
        json!({"scope": "room"}),
    );

    let errors: Vec<_> = landmarks(&result)
        .iter()
        .map(|l| l["errors"].clone())
        .collect();
    assert_eq!(errors, [0, 1]);
}

/// The kinds of event a run's writer may hold, and some it may not.
const KINDS: [EventKind; 12] = [
    EventKind::UnparsedLine,
    EventKind::TranscriptLine,
    EventKind::NodeIdentityChange,
    EventKind::RepeatReference,
    EventKind::RepeatOwner,
    EventKind::HookObservation,
    EventKind::PromptMatch,
    EventKind::CompletionEvent,
    EventKind::CertificateRecord,
    EventKind::PinCandidate,
    EventKind::JoinRequest,
    EventKind::SegmentRefusal,
];

/// A landmark as long as LMK-02's limits let one be, in the characters
/// that cost the most model tokens.
fn longest_landmark(writer: WriterId, seq: u64) -> ClosedSpan {
    let width = MOST_CHARACTERS / MOST_NAMES;
    let many = 1 << 53;
    let name = |n: usize| {
        let name = "0a".repeat(width / 2);
        format!(
            "{}{name}",
            ["0A", "1B", "2C", "3D"][n % 4].repeat(1 + n / 4)
        )[..width]
            .to_owned()
    };
    let names = || Names {
        shown: (0..MOST_NAMES).map(|n| (name(n), many)).collect(),
        left_out: usize::MAX,
    };
    let at = Seq::new(seq).unwrap();

    ClosedSpan {
        writer,
        from: at,
        to: at,
        headline: StructuralHeadline {
            turns: Some((many, many)),
            events: KINDS.iter().map(|k| (k.as_str(), many)).collect(),
            tools: names(),
            files: names(),
            errors: many,
            purged: many,
        },
    }
}

/// SRS §9.2: each call stays within the cap, and its cursor goes on with
/// the first landmark left out.
#[test]
fn the_longest_landmarks_are_listed_one_call_each_within_the_cap() {
    let f = fixture_of(&lines(3, 5));
    let spans = [3, 2, 1].map(|n| longest_landmark(f.ingested.writer, n));
    let mut server = f.server().with_landmarks(Box::new(Spans(spans.into())));
    let mut arguments = json!({"scope": "room"});
    let mut listed = Vec::new();

    for more in [true, true, false] {
        let result = tool(&mut server, "landmark_list", arguments.clone());

        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(tokens::estimate(text) <= CAP, "{}", tokens::estimate(text));
        let envelope = envelope_of(&result);
        assert_eq!(envelope["truncated"], more);
        arguments["cursor"] = envelope["next_cursor"].clone();
        listed.extend(ranges(&result));
        let cut = server.take_notes().contains(&Note::Truncated(TOOL));
        assert_eq!(cut, more);
    }

    assert_eq!(listed.len(), 3);
    assert!(
        listed
            .iter()
            .zip([3, 2, 1])
            .all(|(r, n)| r.ends_with(&n.to_string())),
        "{listed:?}"
    );
}

#[test]
fn many_short_landmarks_fill_a_call_to_near_its_cap() {
    let f = fixture_of(&lines(3, 5));
    let many: Vec<u64> = (1..=200).rev().collect();
    let mut server = server_of(&f, &many);

    let result = tool(&mut server, "landmark_list", json!({"scope": "room"}));

    let cost = tokens::estimate(result["content"][0]["text"].as_str().unwrap());
    assert!((CAP * 3 / 4..=CAP).contains(&cost), "{cost}");
}

#[test]
fn a_cursor_that_names_no_closed_span_or_does_not_read_is_refused() {
    let f = fixture_of(&lines(3, 5));
    let mut server = server_of(&f, &[1]);
    let elsewhere = Cursor {
        writer: f.ingested.writer,
        seq: Seq::new(2).unwrap(),
        offset: 0,
        to: Seq::new(2).unwrap(),
    };

    for cursor in [json!(elsewhere.encode()), json!("zz"), json!(3)] {
        let arguments = json!({"scope": "room", "cursor": cursor});
        let result = tool(&mut server, "landmark_list", arguments);

        assert_eq!(refusal(&result), BAD_CURSOR, "{cursor}");
    }
}

/// I6, ENG-03: a list cut short would read as all there is.
#[test]
fn landmarks_that_could_not_be_read_are_refused_and_noted_with_their_cause() {
    let f = fixture_of(&lines(3, 5));
    for (fails, want) in [
        (
            (|| LandmarksError::TimedOut) as fn() -> LandmarksError,
            Unread::LandmarksInTime,
        ),
        (
            || LandmarksError::Unread("w:3 is corrupt".into()),
            Unread::Record,
        ),
    ] {
        let mut server = f.server().with_landmarks(Box::new(Failing(fails)));

        let result = tool(&mut server, "landmark_list", json!({"scope": "room"}));

        assert_eq!(unread_by(&server, TOOL, &refusal(&result)), want);
    }
}

/// ENG-03: the deadline is the whole call's, so it starts even for a call
/// refused before any landmark is read.
#[test]
fn the_deadline_starts_with_the_call() {
    let f = fixture_of(&lines(3, 5));
    let started = Rc::new(Cell::new(0));
    let mut server = f
        .server()
        .with_landmarks(Box::new(Late(Rc::clone(&started))));

    let refused = tool(&mut server, "landmark_list", json!({"tier": 7}));
    assert_eq!((refusal(&refused).as_str(), started.get()), (BAD_TIER, 1));

    let late = tool(&mut server, "landmark_list", json!({"scope": "room"}));
    let noted = unread_by(&server, TOOL, &refusal(&late));
    assert_eq!((noted, started.get()), (Unread::LandmarksInTime, 2));
}

#[test]
fn a_server_given_no_reader_refuses_rather_than_listing_none() {
    let f = fixture_of(&lines(3, 5));
    let mut server = f.server().with_landmarks(Box::new(NoReader));

    let result = tool(&mut server, "landmark_list", json!({"scope": "room"}));

    assert_eq!(unread_by(&server, TOOL, &refusal(&result)), Unread::Record);
}

/// RCL-05: a span the scope does not reach is left out, whoever hands it
/// over.
#[test]
fn a_span_of_a_writer_out_of_scope_is_not_listed() {
    let f = fixture_of(&lines(3, 5));
    let foreign = span(WriterId::derive(&[9; 32]), 1, Vec::new());
    let own = span(f.ingested.writer, 2, Vec::new());
    let record = Unscoped(vec![foreign, own]);
    let mut server = f.server().with_landmarks(Box::new(record));

    let result = tool(&mut server, "landmark_list", json!({"scope": "room"}));

    let listed = ranges(&result);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].ends_with('2'), "{listed:?}");
}

/// ENG-04: the error keeps its cause, and says each in words.
#[test]
fn a_landmarks_error_keeps_the_cause_of_a_failed_read_alone() {
    let unread = LandmarksError::Unread("w:3 is corrupt".into());

    assert_eq!(
        unread.to_string(),
        "the landmarks do not read: w:3 is corrupt"
    );
    assert_eq!(unread.source().unwrap().to_string(), "w:3 is corrupt");
    for (e, want) in [
        (LandmarksError::TimedOut, "the deadline passed"),
        (
            LandmarksError::NoSuchSpan,
            "no closed span holds the address",
        ),
    ] {
        assert_eq!(e.to_string(), want);
        assert!(e.source().is_none(), "{want}");
    }
}
