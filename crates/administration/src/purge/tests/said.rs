//! What a purge says: its scope in words, what it erased beside its
//! ranges, the step that failed, and why it was refused (ADM-07, SEC-31).

use super::*;

/// SEC-31, I6: a payload file no event references is counted, and where
/// it cannot be removed the erasure stands and says so, with its record.
#[test]
fn a_purge_reports_the_payload_files_no_event_references_and_the_step_that_failed() {
    for removable in [true, false] {
        let mut f = fixture();
        let stray = f.payloads().join("a".repeat(64));
        std::fs::create_dir_all(f.payloads()).unwrap();
        if removable {
            std::fs::write(&stray, "a copy of a purged line").unwrap();
        } else {
            std::fs::create_dir(&stray).unwrap();
        }
        let plan = ready(f.plan(1, 1));

        let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();

        assert_eq!((done.erased, done.tombstones.len()), (1, 1));
        assert_eq!(done.unreferenced, 1);
        assert_eq!(done.finish_failure.is_none(), removable);
        assert_eq!(done.finished.vacuumed, removable);
        assert_eq!(stray.exists(), !removable);
    }
}

/// ADM-07, I6: a person reads why a purge took nothing, and the audit log
/// names the same cause in words of its own, never content.
#[test]
fn each_refusal_says_why_and_audits_its_cause() {
    let writer = WriterId::derive(&[1; 32]);
    let kept = Refusal::Kept {
        address: Address::new(writer, seq(3)),
        kind: EventKind::KeyEvent,
    };
    let causes = [
        (Refusal::NothingHeld, "holds no event in the range"),
        (Refusal::NothingSelected, "no prompt commitment left"),
        (kept, "a purge keeps"),
        (Refusal::PendingIngest { writer }, "parinn ingest"),
    ];

    let mut details = Vec::new();
    for (refusal, said) in causes {
        let shown = refusal.to_string();
        assert!(shown.contains(said), "{shown}");
        assert!(refusal.detail().starts_with("refused: "));
        details.push(refusal.detail());
    }

    details.sort_unstable();
    details.dedup();
    assert_eq!(details.len(), 4, "each cause has a detail of its own");
}

#[test]
fn a_scope_reads_back_from_its_words() {
    let f = fixture();
    let (writer, seat) = (f.ingest.writer, f.ingest.seat);
    for scope in [
        Scope::run("0d3f-a1/agent-7").unwrap(),
        Scope::Writer(writer),
        Scope::Room(f.node.personal_room()),
        Scope::Author(seat),
        Scope::before("2026-01-01T00:30:00+01:00").unwrap(),
        Scope::provenance("web").unwrap(),
        Scope::provenance("tool_result:Read the file").unwrap(),
    ] {
        assert_eq!(Scope::parse(&scope.describe()), Some(scope));
    }
    let short = &writer.to_string()[1..];
    for text in [
        "",
        "run",
        "run a b",
        "writer w",
        &format!("room {short}"),
        &format!("author {short}"),
        "before soon",
        "provenance gossip",
        "since 2026-01-01",
        &format!("range {writer}:1-2"),
    ] {
        assert_eq!(Scope::parse(text), None, "{text}");
    }
}

#[test]
fn a_room_and_an_author_scope_are_named_in_words() {
    let f = fixture();
    let room = f.node.personal_room();

    assert_eq!(Scope::Room(room).describe(), format!("room {room}"));
    assert_eq!(
        Scope::Author(f.ingest.seat).describe(),
        format!("author {}", f.ingest.seat)
    );
}
