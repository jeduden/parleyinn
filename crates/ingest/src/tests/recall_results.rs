//! A recall result that names a purged event holds a copy of it, so no
//! ingest records it. Any other line that names one in an envelope is
//! recorded, and its address reported (SEC-31, I1).

use std::mem::MaybeUninit;

use record::id::{Address, Seq};
use store::search_index::INDEXING_CAP;
use testkit::transcript::{self, mcp_pair, pair};

use super::resume_and_forks::{observe_start, typed};
use super::*;

/// An envelope whose items are the events `seqs` of the run `owner`
/// recorded.
pub(crate) fn envelope(owner: &Ingested, seqs: &[u64]) -> String {
    let item = |seq: &u64| {
        let at = Address::new(owner.writer, Seq::new(*seq).unwrap());
        json!({"address": at.full(&owner.room)})
    };

    transcript::envelope(&seqs.iter().map(item).collect())
}

/// `lines` as a transcript holds them.
fn written(lines: &[Value]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The lines of a call of `tool`, one of an MCP server's, and of its
/// result `text`, numbered `n`.
pub(crate) fn called(tool: &str, n: u64, text: &str) -> String {
    written(&mcp_pair(tool, n, text).unwrap())
}

/// A tool of ParleyInn's own MCP server.
pub(crate) const RECALL: &str = "mcp__parinn__event_get";

/// A home whose one run recorded three lines, and that run.
fn recorded(dir: &TempDir) -> (Home, Ingested) {
    let home = home(dir);
    let parent = transcript(dir, &numbered("p", 1, 3));
    let owner = ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();

    (home, owner)
}

/// Ingests `lines` as the transcript `name` beside the one `dir` holds.
fn ingested(dir: &TempDir, home: &Home, name: &str, lines: &[String]) -> Ingested {
    let path = dir.path().join(name);
    std::fs::write(&path, lines.concat()).unwrap();

    ingest_path(home, &path, &redactor(), &mut OsEntropy).unwrap()
}

/// The content of each event `read` recorded.
fn kept(home: &Home, read: &Ingested) -> Vec<String> {
    let store = Store::open(&home.store()).unwrap();
    let log = store.log(read.writer).unwrap();

    log.iter()
        .map(|e| e.content.as_ref().unwrap().to_string())
        .collect()
}

#[test]
fn a_recall_result_naming_a_purged_event_is_refused_and_one_naming_a_held_one_recorded() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let plugin = "mcp__plugin_parinn_parinn__event_search";
    let lines = [
        called(RECALL, 1, &envelope(&owner, &[1])),
        called(RECALL, 2, &envelope(&owner, &[2])),
        called(RECALL, 3, &envelope(&owner, &[2, 1])),
        called(plugin, 4, &envelope(&owner, &[1])),
    ];

    let read = ingested(&dir, &home, "later.jsonl", &lines);

    // Each call is recorded, and the one result of a held event.
    assert_eq!(
        (read.recall_results_refused, read.refused, read.events),
        (3, 0, 4 + 1),
        "{read:?}"
    );
    assert_eq!(read.possible_copies, []);
    let kept = kept(&home, &read);
    assert!(kept[2].contains("parinn_envelope"), "{kept:?}");
}

/// SEC-31: what `landmark_list` answered names tools and files of every
/// event of a range, but of those a purge had erased by then.
#[test]
fn a_recorded_landmark_is_refused_once_more_of_its_range_is_purged_than_it_says() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 2);
    let first = Address::new(owner.writer, Seq::FIRST).full(&owner.room);
    let of = |purged: u64, to: u64| {
        let range = format!("{first}-{to}");
        transcript::landmarks(&json!([{"address_range": range, "purged": purged}]))
    };
    let tool = "mcp__parinn__landmark_list";
    let lines = [
        called(tool, 1, &of(0, 3)),
        called(tool, 2, &of(1, 3)),
        called(tool, 3, &of(2, 3)),
        called("mcp__other__read", 4, &of(0, 3)),
    ];

    let read = ingested(&dir, &home, "later.jsonl", &lines);

    assert_eq!(
        (read.recall_results_refused, read.refused, read.events),
        (2, 0, 4 + 2),
        "{read:?}"
    );
    assert_eq!(read.possible_copies.len(), 1, "the other server's");
}

/// Entropy that runs `then` at the draw `left` counts down to, as another
/// command would between two steps of an ingest.
struct Between<F: FnMut()> {
    left: usize,
    then: F,
}

impl<F: FnMut()> key::random::Entropy for Between<F> {
    fn fill<'b>(
        &mut self,
        bytes: &'b mut [MaybeUninit<u8>],
    ) -> Result<&'b mut [u8], key::KeyError> {
        self.left = self.left.wrapping_sub(1);
        if self.left == 0 {
            (self.then)();
        }
        OsEntropy.fill(bytes)
    }
}

/// SEC-31: the purge lands after the ingest decided to record the recall
/// result, before it appends it.
#[test]
fn a_recall_result_planned_before_a_purge_is_read_again_and_refused() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    let ingest = |name: &str, entropy: &mut dyn Entropy| {
        let path = dir.path().join(name);
        std::fs::write(&path, called(RECALL, 1, &envelope(&owner, &[1]))).unwrap();
        ingest_path(&home, &path, &redactor(), entropy).unwrap()
    };
    // As many draws as this ingest makes, the last for the line's event.
    let mut counted = Between {
        left: 0,
        then: || {},
    };
    assert_eq!(ingest("counted.jsonl", &mut counted).events, 2);
    let mut racing = Between {
        left: 0_usize.wrapping_sub(counted.left),
        then: || purged(&home, owner.writer, 1),
    };

    let read = ingest("raced.jsonl", &mut racing);

    assert_eq!(read.read_again, 1, "the purge went first");
    assert_eq!(
        (read.recall_results_refused, read.events),
        (1, 1),
        "{read:?}"
    );
    assert_eq!(kept(&home, &read).len(), 1, "the call alone");
}

/// SEC-31, I1: only ParleyInn's own server's word makes a line a copy.
/// A person, the model, a web page or any other tool's output may name a
/// purged event as well, so such a line is kept, and its address told.
#[test]
fn a_line_that_names_a_purged_event_without_being_its_recall_result_is_kept_and_reported() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let named = envelope(&owner, &[1]);
    let held = Address::new(owner.writer, Seq::new(2).unwrap()).full(&owner.room);
    let page = transcript::envelope(&json!([{"address": held, "content": named}]));
    observe_start(&home, "s1", false);
    let edited = |n, edit: &dyn Fn(&mut [Value])| {
        let mut lines = pair(n, &named).unwrap();
        edit(&mut lines);
        written(&lines)
    };
    let mut answer = transcript::recorded("the model's text", |l| {
        l["type"] == "assistant" && l["message"]["content"][0]["type"] == "text"
    })
    .unwrap();
    answer["message"]["content"][0]["text"] = json!(named);
    let cut = called(RECALL, 9, &named);
    let lines = [
        typed(&named, "p1", "typed"),
        written(&[answer]),
        edited(1, &|l| {
            l[0]["message"]["content"][0]["input"]["command"] = json!(named);
        }),
        edited(2, &|l| {
            l[0]["message"]["content"][0]["name"] = json!("WebFetch")
        }),
        called("mcp__other__event_get", 3, &named),
        // Its call is in no line this ingest reads, so its tool is unknown.
        edited(4, &|l| {
            l[1]["message"]["content"][0]["tool_use_id"] = json!("none")
        }),
        // Its type is one no supported version records.
        edited(5, &|l| l[1]["type"] = json!("user_v9")),
        // Its harness stopped as it wrote it.
        format!("{}\n", &cut[..cut.len() - 9]),
        // A held page it recalls names the purged event.
        called(RECALL, 6, &page),
    ];

    let read = ingested(&dir, &home, "s1.jsonl", &lines);

    assert_eq!(read.recall_results_refused, 0, "{read:?}");
    let classes = super::resume_and_forks::classes(&home, read.writer);
    let named_by: Vec<&str> = read
        .possible_copies
        .iter()
        .map(|a| classes[usize::try_from(a.seq.get()).unwrap() - 1].as_str())
        .collect();
    assert_eq!(
        named_by,
        [
            "user",
            "assistant",
            "tool_call",
            "tool_result:Bash",
            "web",
            "mcp:other",
            "harness_text",
            "unparsed",
            "unparsed",
            "mcp:parinn",
        ]
    );
    // Beside them, the calls that name no event.
    assert_eq!(read.events, named_by.len() + 6, "{classes:?}");
}

/// SEC-05: an event carries only the head of a line too long to hold, so
/// what it names is read from the whole line. No recall result is so long
/// (RCL-03): this is another tool's.
#[test]
fn a_line_too_long_to_hold_that_names_a_purged_event_past_its_head_is_kept_and_reported() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let mut far = "far ".repeat(INDEXING_CAP / 4 + 1);
    far.push_str(&envelope(&owner, &[1]));
    let path = dir.path().join("long.jsonl");
    std::fs::write(&path, called("Bash", 1, &far)).unwrap();
    let inputs = Inputs {
        window_bytes: Some(4 << 10),
        ..Inputs::default()
    };

    let read = ingest_with(&home, &path, &redactor(), &inputs, &mut OsEntropy).unwrap();

    assert_eq!((read.events, read.recall_results_refused), (2, 0));
    let result = Address::new(read.writer, Seq::new(2).unwrap());
    assert_eq!(read.possible_copies, [result]);
}

/// A repeat reference holds no content, so it is no copy: the event it
/// names is, and was reported when it was read.
#[test]
fn a_repeated_line_that_names_a_purged_event_is_reported_once_for_the_event_that_holds_it() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let lines = [written(&pair(1, &envelope(&owner, &[1])).unwrap())];

    let first = ingested(&dir, &home, "first.jsonl", &lines);
    let second = ingested(&dir, &home, "second.jsonl", &lines);

    assert_eq!(first.possible_copies.len(), 1);
    assert_eq!((second.events, second.references), (2, 2));
    assert_eq!(second.possible_copies, []);
}

/// REC-07, REC-04: nothing of a refused line is kept to compare it by, so
/// it ends the prefix a rewritten transcript shares with what was
/// ingested; the rest is read again, and the line refused again. Left out
/// of the rewritten transcript, it ends nothing: the prefix is that of the
/// ingested lines.
#[test]
fn a_refused_line_ends_the_prefix_a_rewritten_transcript_shares() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let plain = |n: u64| format!("{}\n", json!({"line": n}));
    let result = called(RECALL, 1, &envelope(&owner, &[1]));
    let refused = result.lines().last().unwrap().to_owned() + "\n";
    let call = result.trim_end_matches(&refused).to_owned();
    let lines = |with: bool, last: u64| {
        let refused = with.then(|| refused.clone());
        let head = [plain(1), call.clone()].into_iter().chain(refused);
        head.chain([plain(3), plain(last)]).collect::<Vec<_>>()
    };
    for (kept_in, again, appended) in [(true, 1, 2), (false, 0, 1)] {
        let name = format!("{kept_in}.jsonl");
        let first = ingested(&dir, &home, &name, &lines(true, 4));
        assert_eq!((first.recall_results_refused, first.events), (1, 4));

        let second = ingested(&dir, &home, &name, &lines(kept_in, 5));

        assert_eq!(
            (second.generation, second.recall_results_refused),
            (2, again)
        );
        assert_eq!(second.events, appended, "{kept_in}");
        let held = kept(&home, &second);
        assert_eq!(held.len(), 4 + appended, "the first generation stays");
        assert!(held.iter().all(|t| !t.contains("parinn_envelope")));
    }
}
