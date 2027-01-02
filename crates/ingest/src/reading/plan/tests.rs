use record::id::{RoomId, Seq};

use record::id::Address;

use super::*;
use crate::reading::found::Tally;

#[test]
fn the_directory_s_other_transcripts_give_their_uuids() {
    let dir = testkit::TempDir::new().unwrap();
    let own = dir.path().join("own.jsonl");
    std::fs::write(&own, "{\"uuid\":\"mine\"}\n").unwrap();
    std::fs::write(
        dir.path().join("other.jsonl"),
        "{\"uuid\":\"u1\"}\nnot json\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("notes.txt"), "{\"uuid\":\"u2\"}\n").unwrap();
    std::fs::create_dir(dir.path().join("sub.jsonl")).unwrap();

    let served = BTreeSet::from([dir.path().join("other.jsonl")]);

    let found = sibling_uuids(
        &dir.path().to_string_lossy(),
        &own.to_string_lossy(),
        &served,
        &|| false,
    )
    .unwrap();
    let unserved = sibling_uuids(
        &dir.path().to_string_lossy(),
        &own.to_string_lossy(),
        &BTreeSet::new(),
        &|| false,
    )
    .unwrap();

    assert_eq!(found.all, BTreeSet::from(["u1".to_owned()]));
    assert_eq!(found.served, found.all, "a transcript a server serves");
    assert!(unserved.served.is_empty());
    let none = sibling_uuids(
        &dir.path().join("none").to_string_lossy(),
        "",
        &BTreeSet::new(),
        &|| false,
    )
    .unwrap();
    assert!(none.all.is_empty());
}

#[test]
fn a_transcript_or_directory_that_cannot_be_read_is_kept_unread_with_why() {
    let dir = testkit::TempDir::new().unwrap();
    std::fs::write(dir.path().join("good.jsonl"), "{\"uuid\":\"u1\"}\n").unwrap();
    std::fs::create_dir(dir.path().join("sub.jsonl")).unwrap();
    let directory = dir.path().to_string_lossy().into_owned();

    let found = sibling_uuids(&directory, "", &BTreeSet::new(), &|| false).unwrap();
    let missing = sibling_uuids(&format!("{directory}/none"), "", &BTreeSet::new(), &|| {
        false
    })
    .unwrap();

    assert_eq!(found.all, BTreeSet::from(["u1".to_owned()]));
    assert_eq!(found.unread.len(), 1);
    assert_eq!(found.unread[0].0, dir.path().join("sub.jsonl"));
    assert!(
        found.unread[0].1.contains("not a regular file"),
        "{:?}",
        found.unread
    );
    assert_eq!(missing.unread.len(), 1);
    assert_eq!(missing.unread[0].0, dir.path().join("none"));
}

#[test]
fn an_entry_of_the_listing_that_failed_is_kept_unread_beside_the_ones_that_read() {
    let dir = testkit::TempDir::new().unwrap();
    let later = dir.path().join("later.jsonl");
    std::fs::write(&later, "{\"uuid\":\"u1\"}\n").unwrap();
    let listing = vec![Err(std::io::Error::other("entry failed")), Ok(later)];

    let found = sibling_uuids_of(
        Ok(listing.into_iter()),
        "/nowhere",
        "",
        &BTreeSet::new(),
        &|| false,
    )
    .unwrap();

    assert_eq!(
        found.unread,
        [(PathBuf::from("/nowhere"), "entry failed".to_owned())]
    );
    assert_eq!(found.all, BTreeSet::from(["u1".to_owned()]));
}

#[test]
fn what_could_not_be_read_is_named_as_the_redactor_shows_it() {
    let secret = "0f0e0d0c-0000-0000-0000-000000000001";
    let named = Named {
        path: String::new(),
        directory: String::new(),
        redacted_path: String::new(),
        name: String::new(),
    };
    let inputs = Inputs::default();
    let source = store::Source {
        id: 1,
        path: String::new(),
        generation: 1,
        directory: String::new(),
        position: store::Position::start(),
        purged: Vec::new(),
        held_since: None,
        lost: false,
        marked_at: 0,
    };
    let dir = testkit::TempDir::new().unwrap();
    let store = Store::open(&dir.path().join("s.db")).unwrap();
    let mut recorder = crate::reading::Recorder::Cli;
    let runs = Runs::load(&store, "", &mut recorder).unwrap();
    let mut planner = Planner::new(&store, &named, &inputs, &source, &runs).unwrap();
    assert!(
        planner.unread(&Redactor::new(&[]).unwrap().0).is_empty(),
        "nothing is read before it is needed"
    );
    planner.siblings = Some(Siblings {
        unread: vec![(
            PathBuf::from(format!("/d/{secret}.jsonl")),
            "why".to_owned(),
        )],
        ..Siblings::default()
    });
    let (redactor, _) = Redactor::new(&[]).unwrap();
    let redactor = redactor
        .with_identifiers(&{
            let mut ids = redaction::account::HarnessAccountIdentifiers::default();
            ids.learn(&format!(
                "{{\"attachment\":{{\"type\":\"credential_org\",\"organizationUuid\":\"{secret}\"}}}}"
            ));
            ids
        })
        .unwrap();

    let unread = planner.unread(&redactor);

    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].name, "[REDACTED:organization_id]");
    assert_eq!(unread[0].why, "why");
}

#[test]
fn a_path_is_compared_with_its_links_resolved_when_they_can_be() {
    let dir = testkit::TempDir::new().unwrap();
    let real = dir.path().join("real.jsonl");
    std::fs::write(&real, "").unwrap();

    assert_eq!(canonical(&real), real.canonicalize().unwrap());
    let missing = dir.path().join("missing.jsonl");
    assert_eq!(canonical(&missing), missing);
}

#[cfg(unix)]
#[test]
fn a_link_to_a_transcript_compares_as_the_transcript_it_names() {
    let dir = testkit::TempDir::new().unwrap();
    let real = dir.path().join("real.jsonl");
    std::fs::write(&real, "").unwrap();
    let link = dir.path().join("link.jsonl");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    assert_ne!(link, real.canonicalize().unwrap());
    assert_eq!(canonical(&link), real.canonicalize().unwrap());
}

fn home(dir: &testkit::TempDir) -> Home {
    Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap()
}

fn redactor() -> Redactor {
    Redactor::new(&[]).unwrap().0
}

#[test]
fn a_witnessed_line_repeating_an_event_whose_content_was_erased_is_refused() {
    let dir = testkit::TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, "{\"uuid\":\"u1\"}\n").unwrap();
    crate::ingest_path(&home, &parent, &redactor(), &mut key::random::OsEntropy).unwrap();
    // The content gone while its place stays: no refused copy names it.
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE events SET content = NULL
             WHERE rowid IN (SELECT event FROM transcript_places)",
            [],
        )
        .unwrap();
    let path = dir
        .path()
        .join("5e55a0de-0000-4000-8000-00000000000a.jsonl");
    std::fs::write(&path, "{\"uuid\":\"u1\"}\n{\"uuid\":\"u2\"}\n").unwrap();

    let ingested = crate::live::ingest_live(
        &home,
        &path,
        &redactor(),
        &Inputs::default(),
        &mut crate::live::RunSeats::default(),
        None,
        &mut key::random::OsEntropy,
        &|| false,
    )
    .unwrap()
    .unwrap();

    assert_eq!((ingested.refused, ingested.events), (1, 1));
    assert_eq!(ingested.witnessed_repeats, 0);
}

#[test]
fn a_uuid_redaction_would_change_is_not_kept_beside_its_line_s_place() {
    let dir = testkit::TempDir::new().unwrap();
    let home = home(&dir);
    let path = dir.path().join("run.jsonl");
    std::fs::write(
        &path,
        "{\"uuid\":\"u1\"}\n{\"uuid\":\"AKIAIOSFODNN7EXAMPLE\"}\n",
    )
    .unwrap();

    crate::ingest_path(&home, &path, &redactor(), &mut key::random::OsEntropy).unwrap();

    let store = Store::open(&home.store()).unwrap();
    let source = store.source(&path.to_string_lossy()).unwrap().unwrap();
    let kept: Vec<Option<String>> = store
        .placed(source.id)
        .unwrap()
        .into_iter()
        .map(|p| p.place.uuid)
        .collect();
    assert_eq!(kept, [Some("u1".to_owned()), None]);
    // The store's file and its write-ahead log, where committed rows
    // lie until a checkpoint.
    let store_file = home.store();
    let files: Vec<_> = std::fs::read_dir(store_file.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    assert!(files.len() > 1, "the write-ahead log is read too");
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            !bytes.windows(20).any(|w| w == b"AKIAIOSFODNN7EXAMPLE"),
            "{}",
            file.display()
        );
    }
}

#[test]
fn a_uuid_is_kept_only_when_redaction_leaves_it_whole() {
    let redactor = redactor();

    assert_eq!(
        kept_uuid(&json!({"uuid": "u1"}), &redactor),
        Some("u1".to_owned())
    );
    assert_eq!(
        kept_uuid(&json!({"uuid": "AKIAIOSFODNN7EXAMPLE"}), &redactor),
        None
    );
    assert_eq!(kept_uuid(&json!({"uuid": 7}), &redactor), None);
    assert_eq!(kept_uuid(&json!({}), &redactor), None);
}

#[test]
fn a_background_end_line_notes_the_call_it_ends_and_one_that_does_not_read_is_drift() {
    let line = |content: &str| {
        json!({
            "type": "user",
            "promptSource": "system",
            "origin": {"kind": "task-notification"},
            "version": "2.1.296",
            "message": {"role": "user", "content": content},
        })
    };
    let event = NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::HarnessText,
        content: json!({}),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let mut plan = Plan {
        events: vec![event.clone(), event],
        ..Plan::default()
    };

    plan.ending(
        &line("<task-notification>\n<task-id>t1</task-id>\n<tool-use-id>toolu_9</tool-use-id>\n"),
        &redactor(),
    );
    plan.ending(
        &line("<task-notification>\n<task-id>t1</task-id>\n"),
        &redactor(),
    );
    plan.ending(&json!({"type": "user"}), &redactor());

    assert_eq!(plan.completions, [(1, "toolu_9".to_owned())]);
    let mut tally = Tally::default();
    plan.found.tally(None, &mut tally);
    let drifts = tally.drifts;
    assert_eq!(drifts.len(), 1, "{drifts:?}");
    assert!(drifts[0].contains("2.1.296"), "{drifts:?}");
}

#[test]
fn only_a_decision_that_records_no_line_is_counted_as_a_refusal() {
    assert_eq!(refusal(&Decision::Refused), Some(Found::Refused));
    let recalled = refusal(&Decision::RecallResultRefused);
    assert_eq!(recalled, Some(Found::RecallResultRefused));
    for other in [
        Decision::Own,
        Decision::Released,
        Decision::Conflict,
        Decision::Hold,
    ] {
        assert_eq!(refusal(&other), None);
    }
}

#[test]
fn a_line_that_does_not_parse_has_a_class_like_any_other() {
    let line = Classified::Line(Provenance::Web, None);

    assert_eq!(class_of(&line), &Provenance::Web);
    let unparsed = Classified::Unparsed(None);
    assert_eq!(class_of(&unparsed), &Provenance::Unparsed);
}

/// SEC-31, I1: a line is a copy by the word of ParleyInn's own server
/// alone, and only of an event a purge erased.
#[test]
fn a_recall_result_of_an_erased_event_is_a_copy_and_any_other_line_naming_it_only_may_be() {
    let dir = testkit::TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let (writer, device) = (WriterId::derive(&[1; 32]), WriterId::derive(&[2; 32]));
    let event = |n| NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": n}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    };
    store.append(writer, &[event(1), event(2)]).unwrap();
    let (first, last) = (Seq::FIRST, Seq::FIRST);
    let erase = [store::Erase {
        writer,
        first,
        last,
    }];
    store.purge(device, &[], &erase).unwrap();
    let envelope = |items: &[(u64, &str)]| {
        let room = RoomId::derive(&[1; 32], &[1; 16]);
        let item = |(seq, content): &(u64, &str)| {
            let address = Address::new(writer, Seq::new(*seq).unwrap()).full(&room);
            json!({"address": address, "content": content})
        };
        testkit::transcript::envelope(&items.iter().map(item).collect())
    };
    let own = Provenance::Mcp("parinn".to_owned());
    let of = |class: &Provenance, text: &str| {
        let pair = testkit::transcript::mcp_pair("mcp__parinn__event_get", 1, text).unwrap();
        copied(&store, class, &pair[1].to_string(), None).unwrap()
    };

    let erased = envelope(&[(1, "")]);
    assert_eq!(of(&own, &erased), Some(Copied::Recalled));
    for other in [Provenance::Web, Provenance::Mcp("docs".to_owned())] {
        assert_eq!(of(&other, &erased), Some(Copied::Possibly), "{other:?}");
    }
    for other in ["no envelope", &envelope(&[(2, "")]), &envelope(&[(3, "")])] {
        assert_eq!(of(&own, other), None, "{other}");
        assert_eq!(of(&Provenance::Web, other), None, "{other}");
    }
    // A held page that names the event, recalled alone and before it.
    let page = envelope(&[(2, &erased)]);
    assert_eq!(of(&own, &page), Some(Copied::Possibly));
    let both = envelope(&[(2, &erased), (1, "")]);
    assert_eq!(of(&own, &both), Some(Copied::Recalled));
    // A landmark over both, derived before the purge and after it.
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let range = format!("{}-2", Address::new(writer, Seq::FIRST).full(&room));
    for (purged, want) in [(0, Some(Copied::Recalled)), (1, None), (2, None)] {
        let landmark = json!([{"address_range": range, "purged": purged}]);
        let text = testkit::transcript::landmarks(&landmark);
        assert_eq!(of(&own, &text), want, "{purged}");
    }
}

/// A plan with every field filled, its one line a long one in `dir`.
fn full(dir: &testkit::TempDir) -> Plan {
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "x\n").unwrap();
    let long = read::Long {
        offset: 0,
        length: 2,
        digest: record::digest::Digest::of(&[b"x\n"]),
        terminated: true,
    };
    let (text, _) = LongText::redact(&path, dir.path(), &long, &redactor()).unwrap();
    let writer = WriterId::derive(&[1; 32]);
    let place = Place {
        line: 1,
        offset: 0,
        length: 2,
        uuid: None,
    };

    Plan {
        events: vec![NewEvent {
            kind: EventKind::TranscriptLine,
            provenance: Provenance::HarnessText,
            content: json!({}),
            commitment_key: CommitmentKey::from_bytes([7; 32]),
            transcript_timestamp: None,
        }],
        places: vec![place.clone()],
        ends: vec![(writer, true, 2)],
        hold: true,
        found: Findings::default(),
        refused_places: vec![place],
        refused_to: Some((1, 2)),
        prompts: vec![(0, "p1".to_owned(), Outcome::Matched)],
        completions: vec![(0, "toolu_1".to_owned())],
        unread: vec![crate::UnreadSource {
            name: "t2".to_owned(),
            why: "why".to_owned(),
        }],
        long: BTreeMap::from([(0, text)]),
    }
}

#[test]
fn a_cleared_plan_holds_no_line_and_keeps_what_the_whole_ingest_reports() {
    let dir = testkit::TempDir::new().unwrap();
    let mut plan = full(&dir);

    plan.clear();

    // Every field is named here, so one added to the plan does not build
    // until it is said whether `clear` takes it.
    let Plan {
        events,
        places,
        ends,
        refused_places,
        refused_to,
        long,
        hold,
        unread,
        // What was found of the lines is `keep`'s to take.
        found: _,
        prompts,
        completions,
    } = plan;
    assert!(prompts.is_empty() && completions.is_empty());
    assert!(events.is_empty() && places.is_empty() && ends.is_empty());
    assert!(refused_places.is_empty() && refused_to.is_none() && long.is_empty());
    assert!(hold);
    assert_eq!(unread.len(), 1);
}
