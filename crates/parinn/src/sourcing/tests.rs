use record::id::{Address, Seq};

use crate::tests::{DEV, Process, audited, store_sql};

/// What an ingest of a one-line transcript found.
fn ingested(p: &Process) -> ingest::Ingested {
    let path = p.transcript("{\"n\":1}\n");

    ingest::ingest_path(
        &administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap(),
        std::path::Path::new(&path),
        &redaction::Redactor::new(&[]).unwrap().0,
        &mut key::random::OsEntropy,
    )
    .unwrap()
}

/// How many audit entries of `p` count `counter`.
fn counted(p: &Process, counter: &str) -> usize {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .count()
}

#[test]
fn each_finding_of_a_transcript_source_is_audited_once() {
    let p = Process::new();
    let mut found = ingested(&p);
    found.new_generation = true;
    found.conflicts = 2;
    found.owners_chosen = 1;
    found.hold_started = true;
    found.released = 3;
    found.refused = 2;
    found.recall_results_refused = 3;
    found.unchecked = 2;
    let at = |n| Address::new(found.writer, Seq::new(n).unwrap());
    found.possible_copies = vec![at(3), at(8)];

    p.with_context(&DEV, |ctx| super::audit(ctx, &found, &mut Vec::new()));

    assert_eq!(counted(&p, "new_transcript_generation"), 1);
    assert_eq!(counted(&p, "repeat_conflicts"), 2);
    assert_eq!(counted(&p, "repeat_owner_chosen"), 1);
    assert_eq!(counted(&p, "repeat_held"), 1);
    assert_eq!(counted(&p, "repeat_released"), 3);
    assert_eq!(counted(&p, "repeat_of_purged_refused"), 2);
    assert_eq!(counted(&p, "recall_result_of_purged_refused"), 3);
    assert_eq!(counted(&p, "repeat_of_purged_unchecked"), 2);
    let kept: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("possible_copy_of_purged_kept"))
        .map(|e| format!("{}: {}", e.kind, e.detail))
        .collect();
    let says = "failed: kept an event that names a purged event in an envelope and may hold a copy of it, at";
    assert_eq!(kept, [3, 8].map(|n| format!("{says} {}", at(n))));
}

#[test]
fn an_ingest_that_found_nothing_audits_nothing() {
    let p = Process::new();
    let found = ingested(&p);

    p.with_context(&DEV, |ctx| super::audit(ctx, &found, &mut Vec::new()));

    for counter in [
        "new_transcript_generation",
        "repeat_conflicts",
        "repeat_owner_chosen",
        "repeat_held",
        "repeat_released",
        "repeat_of_purged_refused",
        "recall_result_of_purged_refused",
        "repeat_of_purged_unchecked",
        "possible_copy_of_purged_kept",
    ] {
        assert_eq!(counted(&p, counter), 0, "{counter}");
    }
}

#[test]
fn a_finding_the_audit_log_cannot_take_is_said_on_stderr() {
    let p = Process::new();
    let mut found = ingested(&p);
    found.conflicts = 1;
    let audit_dir = p.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit_dir).unwrap_or(());
    std::fs::write(&audit_dir, "").unwrap();
    crate::tests::set_mode(&audit_dir, 0o600);
    let mut stderr = Vec::new();

    p.with_context(&DEV, |ctx| super::audit(ctx, &found, &mut stderr));

    let text = String::from_utf8(stderr).unwrap();
    assert!(
        text.contains("parinn ingest: audit the transcript source: "),
        "{text}"
    );
}

#[test]
fn each_entry_says_its_kind_and_names_the_source() {
    let p = Process::new();
    let mut found = ingested(&p);
    found.new_generation = true;
    found.conflicts = 1;
    found.owners_chosen = 1;
    found.hold_started = true;
    found.released = 1;
    found.refused = 1;
    found.unchecked = 1;
    let name = found.name.clone();

    p.with_context(&DEV, |ctx| super::audit(ctx, &found, &mut Vec::new()));

    let said: Vec<(String, String)> = audited(&p)
        .into_iter()
        .filter(|e| e.operation == "ingest" && e.detail.ends_with(&name))
        .filter_map(|e| Some((e.counter?, e.kind)))
        .collect();
    let expected = [
        ("new_transcript_generation", "truncated"),
        ("repeat_conflicts", "rejected"),
        ("repeat_owner_chosen", "coalesced"),
        ("repeat_held", "truncated"),
        ("repeat_released", "timed-out"),
        ("repeat_of_purged_refused", "rejected"),
        ("repeat_of_purged_unchecked", "failed"),
    ];
    for (counter, kind) in expected {
        assert!(
            said.contains(&(counter.to_owned(), kind.to_owned())),
            "{counter} as {kind}: {said:?}"
        );
    }
}

#[test]
fn a_sibling_transcript_an_ingest_could_not_read_is_audited_and_counted() {
    let p = Process::new();
    let path = p.transcript("{\"n\":1}\n");
    let mut ingested = ingest::ingest_path(
        &administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap(),
        std::path::Path::new(&path),
        &redaction::Redactor::new(&[]).unwrap().0,
        &mut key::random::OsEntropy,
    )
    .unwrap();
    ingested.unread_sources = vec![ingest::UnreadSource {
        name: "sibling".to_owned(),
        why: "not a regular file".to_owned(),
    }];

    p.with_context(&DEV, |ctx| super::audit(ctx, &ingested, &mut Vec::new()));

    let unread = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("ingest_source_unread"))
        .count();
    assert_eq!(unread, 1);
}

#[test]
fn a_sibling_transcript_the_audit_log_cannot_take_is_said_on_stderr() {
    let p = Process::new();
    let path = p.transcript("{\"n\":1}\n");
    let mut ingested = ingest::ingest_path(
        &administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap(),
        std::path::Path::new(&path),
        &redaction::Redactor::new(&[]).unwrap().0,
        &mut key::random::OsEntropy,
    )
    .unwrap();
    ingested.unread_sources = vec![ingest::UnreadSource {
        name: "sibling".to_owned(),
        why: "not a regular file".to_owned(),
    }];

    let audit_dir = p.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit_dir).unwrap_or(());
    std::fs::write(&audit_dir, "").unwrap();
    crate::tests::set_mode(&audit_dir, 0o600);
    let mut stderr = Vec::new();

    p.with_context(&DEV, |ctx| super::audit(ctx, &ingested, &mut stderr));

    let text = String::from_utf8(stderr).unwrap();
    assert!(
        text.contains("parinn ingest: audit the transcript source: "),
        "{text}"
    );
}

/// What an ingest recorded before it failed is audited: the next one
/// goes on past it (I6).
#[test]
fn what_an_ingest_that_failed_part_way_recorded_is_audited() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    store_sql(
        &p,
        "CREATE TRIGGER refusing BEFORE INSERT ON events WHEN NEW.seq = 120
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    );
    let lines: String = (2..=150).map(|n| format!("{{\"n\":{n}}}\n")).collect();
    let path = p.transcript(&format!("{{\"t\":\"AKIAABCDEFGHIJKLMNOP\"}}\n{lines}"));

    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);

    assert_eq!(code, crate::EXIT_FAILURE, "{err}");
    assert!(err.contains("recorded 100 of 150 lines"), "{err}");
    let counts = ["redactions", "new_transcript_generation"].map(|c| counted(&p, c));
    assert_eq!(counts, [1, 1], "{err}");
}
