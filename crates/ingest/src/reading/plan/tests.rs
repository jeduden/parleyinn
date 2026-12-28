use super::*;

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
    assert_eq!(plan.drifts.len(), 1, "{:?}", plan.drifts);
    assert!(plan.drifts[0].contains("2.1.296"), "{:?}", plan.drifts);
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
        released: 1,
        references: 2,
        conflicts: 3,
        refused: 4,
        refused_places: vec![place],
        refused_to: Some((1, 2)),
        unchecked: 5,
        chosen: BTreeSet::from([(writer, writer)]),
        redactions: ["rule"].iter().collect(),
        scan_limited: 6,
        unparsed: 7,
        drifts: vec!["drift".to_owned()],
        prompts: vec![(0, "p1".to_owned(), Outcome::Matched)],
        completions: vec![(0, "toolu_1".to_owned())],
        witnessed_repeats: 8,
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
        released,
        references,
        conflicts,
        refused,
        unchecked,
        scan_limited,
        unparsed,
        witnessed_repeats,
        redactions,
        drifts,
        unread,
        // What the lines say in the device seat is `keep`'s to take.
        prompts: _,
        completions: _,
        chosen: _,
    } = plan;
    assert!(events.is_empty() && places.is_empty() && ends.is_empty());
    assert!(refused_places.is_empty() && refused_to.is_none() && long.is_empty());
    assert!(hold);
    assert_eq!(
        [
            released,
            references,
            conflicts,
            refused,
            unchecked,
            scan_limited,
            unparsed,
            witnessed_repeats
        ],
        [1, 2, 3, 4, 5, 6, 7, 8]
    );
    assert_eq!([redactions.len(), drifts.len(), unread.len()], [1; 3]);
}
