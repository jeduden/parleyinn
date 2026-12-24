//! The tests of `parinn purge`'s scopes other than an address range.

use serde_json::Value;

use super::*;

/// Whether each event of `writer` still holds content.
fn held(p: &Process, writer: WriterId) -> Vec<bool> {
    let (_, store) = open(p);
    let log = store.log(writer).unwrap();

    log.iter().map(|e| e.content.is_some()).collect()
}

#[test]
fn a_run_scope_purges_the_whole_run_and_names_the_scope_it_selected() {
    let (p, writer) = with_a_run();
    let (_, store) = open(&p);
    let run = store.ingested_runs().unwrap()[0].run_name();
    drop(store);

    let (code, out, err) = p.invoke(&["purge", "--run", &run], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    assert!(
        out.starts_with(&format!("purged 4 events of {writer}:1-4; tombstones ")),
        "{out}"
    );
    assert_eq!(held(&p, writer), [false; 4]);
    let acts = crate::tests::recorded(&p);
    let act = acts.iter().find(|a| a["act"] == "purge").unwrap();
    assert_eq!(act["scope"], format!("run {run}"));
    let entry = audited(&p).into_iter().find(|e| e.kind == "purge").unwrap();
    assert!(
        entry.detail.ends_with(&format!(", selected by run {run}")),
        "{}",
        entry.detail
    );
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

#[test]
fn a_writer_scope_takes_a_label_and_a_second_run_of_it_finds_nothing_left() {
    let (p, writer) = with_a_run();

    let (code, out, err) = p.invoke(&["purge", "--writer", "A1", "--json"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(got["purged"], 4);
    assert_eq!(got["ranges"], serde_json::json!([format!("{writer}:1-4")]));
    let (code, _, err) = p.invoke(&["purge", "--writer", &writer.to_string()], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("the scope holds no event left to purge"),
        "{err}"
    );
    assert_eq!(counted(&p, "purge_refused").len(), 1);
}

#[test]
fn a_time_window_purges_what_is_dated_before_it_and_says_what_it_could_not_date() {
    let p = Process::new();
    let lines = concat!(
        r#"{"type":"queue-operation","operation":"dequeue","timestamp":"2025-12-31T23:59:59Z"}"#,
        "\n",
        r#"{"type":"queue-operation","operation":"dequeue","timestamp":"2026-01-01T00:00:00Z"}"#,
        "\n",
        "undated\n",
    );
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(lines)], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let writer = writer_of(&p);

    let (code, out, err) = p.invoke(&["purge", "--before", "2026-01-01"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    assert!(
        out.contains("kept 1 events with no transcript timestamp"),
        "{out}"
    );
    assert_eq!(held(&p, writer), [false, true, true]);
    assert_eq!(
        counted(&p, "purge_refused"),
        ["kept: events with no transcript timestamp, which a time window cannot date before"]
    );
    let (code, out, err) = p.invoke(&["purge", "--before", "2027-01-01", "--json"], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((&got["purged"], &got["undated"]), (&1.into(), &1.into()));
    assert_eq!(held(&p, writer), [false, false, true]);
}

#[test]
fn a_scope_over_a_run_with_a_pending_ingest_marker_is_refused() {
    let (p, writer) = with_a_run();
    let (_, mut store) = open(&p);
    let source = store.sources().unwrap().remove(0);
    let behind = Position {
        seen: source.position.offset + 100,
        ..source.position
    };
    store.advance(source.id, &behind).unwrap();
    drop(store);

    for scope in [
        ["--writer".to_owned(), writer.to_string()],
        ["--provenance".to_owned(), "web".to_owned()],
    ] {
        let (code, _, err) = p.invoke(&["purge", &scope[0], &scope[1]], &DEV);
        assert_eq!(code, EXIT_FAILURE);
        assert!(err.contains("pending ingest marker"), "{err}");
    }
    assert_eq!(held(&p, writer), [true; 4]);
}

#[test]
fn ingest_refuses_a_repeated_line_naming_a_purged_event_and_audits_each_refusal() {
    let p = Process::new();
    let line = |n: u32| format!("{{\"type\":\"x\",\"uuid\":\"u{n}\",\"t\":\"secret {n}\"}}\n");
    let parent: String = (1..=3).map(line).collect();
    transcript_in(&p, "-w-a", "parent.jsonl", parent.as_bytes());
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let writer = Store::open(&home.store()).unwrap().ingested_runs().unwrap()[0].writer;
    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-3")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let late = format!("{}{}", parent, line(9));
    transcript_in(&p, "-w-a", "late-fork.jsonl", late.as_bytes());

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let audit = audit_text(&p);
    assert_eq!(
        audit
            .matches("refused a repeated line whose `uuid` names a purged event, in late-fork")
            .count(),
        3,
        "{audit}"
    );
    let (_, out, _) = p.invoke(&["status", "--json"], &DEV);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["counters"]["repeat_of_purged_refused"]["total"], 3);
    assert!(!audit.contains("secret"), "{audit}");
}

#[test]
fn what_a_purge_kept_is_said_and_a_long_list_is_cut_and_counted() {
    let writer = WriterId::parse(&"ab".repeat(32)).unwrap();
    let kept = Refusal::Kept {
        address: Address::new(writer, Seq::FIRST),
        kind: EventKind::PrincipalAct,
    };
    let selection = Selection {
        kept: vec![kept],
        ..Selection::default()
    };
    let ranges: Vec<String> = (0..SHOWN + 2).map(|n| format!("r{n}")).collect();

    let done = Done {
        act: None,
        plans: Vec::new(),
        tombstones: Vec::new(),
        erased: 3,
        copies: 1,
        prompts: 2,
        unread: 0,
        finished: store::Finished::default(),
    };

    let out = said(&done, &ranges, &["t".to_owned()], &selection);

    assert!(
        out.contains("\n1 of them recall results that held a copy of a purged event"),
        "{out}"
    );
    assert!(out.contains("\nerased 2 prompt commitments"), "{out}");
    assert!(out.contains("r19 and 2 more; tombstones t"), "{out}");
    assert!(
        out.contains("\nkept 1 events of kinds a purge keeps:\n  "),
        "{out}"
    );
}

#[test]
fn a_room_scope_and_an_author_scope_purge_what_their_seats_wrote() {
    for flag in ["--room", "--author"] {
        let (p, writer) = with_a_run();
        let (_, store) = open(&p);
        let seat = store.seat(writer).unwrap().unwrap();
        drop(store);
        let id = if flag == "--room" {
            seat.room.to_string()
        } else {
            seat.seat.to_string()
        };

        let (code, out, err) = p.invoke(&["purge", flag, &id], &DEV);

        assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{flag}: {out}");
        assert_eq!(held(&p, writer), [false; 4], "{flag}");
        let acts = crate::tests::recorded(&p);
        let act = acts.iter().find(|a| a["act"] == "purge").unwrap();
        assert_eq!(
            act["scope"],
            format!("{} {id}", flag.trim_start_matches("--"))
        );
        assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK, "{flag}");
    }
}

#[test]
fn a_room_or_author_that_is_no_id_is_a_usage_error() {
    let p = Process::new();

    for (flag, what) in [("--room", "a room id"), ("--author", "a seat id")] {
        let (code, _, err) = p.invoke(&["purge", flag, "nope"], &DEV);

        assert_eq!(code, EXIT_USAGE);
        assert_eq!(err, format!("parinn purge: {flag} wants {what}\n"));
    }
}

#[test]
fn a_recall_result_of_a_purged_event_read_later_is_refused_and_audited() {
    let (p, writer) = with_a_run();
    let (_, store) = open(&p);
    let room = store.seat(writer).unwrap().unwrap().room;
    drop(store);
    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let at = Address::new(writer, Seq::FIRST).full(&room);
    let copy = format!("{{\"parinn_envelope\":1,\"items\":[{{\"address\":\"{at}\"}}]}}\n");

    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(&copy)], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let refused = counted(&p, "repeat_of_purged_refused");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].starts_with("refused a recall result naming a purged event, in"),
        "{refused:?}"
    );
}
