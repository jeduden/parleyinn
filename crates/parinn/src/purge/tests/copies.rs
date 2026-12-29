//! The tests of what `parinn purge` does to the copies of what it
//! erases, and to an event it cannot read (SEC-31).

use serde_json::{Value, json};
use testkit::transcript::{envelope, mcp_pair, pair};

use super::*;
use crate::tests::transcript_in;

/// `lines` as a transcript holds them.
fn written(lines: &[Value]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The lines of an agent's call of ParleyInn's own server, whose result
/// holds the event at `address`.
fn recalling(address: &str) -> String {
    let text = envelope(&json!([{"address": address}]));
    written(&mcp_pair("mcp__parinn__event_get", 1, &text).unwrap())
}

/// The full form of the address of `writer`'s first event.
fn first_of(p: &Process, writer: WriterId) -> String {
    let (_, store) = open(p);
    let room = store.seat(writer).unwrap().unwrap().room;

    Address::new(writer, Seq::FIRST).full(&room)
}

#[test]
fn a_purge_takes_the_recall_result_naming_its_event_and_audits_its_range_as_a_copy() {
    let (p, writer) = with_a_run();
    let copy = recalling(&first_of(&p, writer));
    p.invoke(&["ingest", "--path", &p.transcript(&copy)], &DEV);
    let range = format!("{writer}:1-1");

    let (code, out, err) = p.invoke(&["purge", "--range", &range, "--json"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((&got["purged"], &got["copies"]), (&2.into(), &1.into()));
    let said: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.kind == "purge")
        .map(|e| e.detail)
        .collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with(&format!("purge of {range} ")));
    assert!(!said[0].contains("copy"), "{said:?}");
    assert!(
        said[1].ends_with(", as a copy of a purged event"),
        "{said:?}"
    );
}

#[test]
fn a_recall_result_of_a_purged_event_read_later_is_refused_and_audited() {
    let (p, writer) = with_a_run();
    let copy = recalling(&first_of(&p, writer));
    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(&copy)], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let refused = counted(&p, "recall_result_of_purged_refused");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].starts_with("refused a line whose recall result names a purged event, in"),
        "{refused:?}"
    );
}

/// Ingests the lines of a shell command that printed an envelope naming
/// `writer`'s first event.
fn print_envelope(p: &Process, writer: WriterId) {
    let text = envelope(&json!([{"address": first_of(p, writer)}]));
    let lines = pair(2, &text).unwrap();
    let path = transcript_in(p, "other", "s2.jsonl", written(&lines).as_bytes());
    let path = path.display().to_string();
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
}

/// A process whose node holds a run, its writer, and a printed envelope
/// naming the run's first event.
fn with_a_printed_envelope() -> (Process, WriterId) {
    let (p, writer) = with_a_run();
    print_envelope(&p, writer);

    (p, writer)
}

/// SEC-31, I1, I6: a line that is no recall result may hold a copy, or
/// more than one, so the purge keeps it and names it in the form its own
/// `--range` takes.
#[test]
fn a_line_that_may_hold_a_copy_stays_and_is_named_to_be_purged_by_its_range() {
    let (p, writer) = with_a_printed_envelope();
    let range = |n: u64| format!("{writer}:{n}-{n}");
    let purge = |range: &str| {
        let (code, out, err) = p.invoke(&["purge", "--range", range, "--json"], &DEV);
        assert_eq!((code, err.as_str()), (EXIT_OK, ""));
        serde_json::from_str::<Value>(&out).unwrap()
    };

    let done = purge(&range(1));

    assert_eq!((&done["purged"], &done["copies"]), (&1.into(), &0.into()));
    let kept = done["possible_copy_ranges"].as_array().unwrap();
    assert_eq!(kept.len(), 1, "{done}");
    let kept = kept[0].as_str().unwrap();
    let audited = counted(&p, "possible_copy_of_purged_kept");
    let at = kept.split_once('-').unwrap().0;
    assert_eq!(
        audited,
        [format!(
            "kept an event that names a purged event in an envelope and may hold a copy of it, at {at}"
        )]
    );
    assert_eq!(purge(kept)["purged"], 1);
    assert_eq!(purge(&range(2))["possible_copy_ranges"], json!([]));
}

#[test]
fn a_person_reads_the_range_of_each_line_kept_that_may_hold_a_copy() {
    let (p, writer) = with_a_printed_envelope();

    let (code, out, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let kept = out.lines().find(|l| l.starts_with("kept ")).unwrap();
    let says = "kept 1 events that name a purged event in an envelope and may hold a copy of it; \
                purge each that does by its range: ";
    assert!(kept.starts_with(says) && kept.ends_with(":2-2"), "{out}");
}

/// I6: the erasure stands, and the command that finishes the purge looks
/// for no copy again, so a purge left pending names those lines itself.
#[test]
fn a_purge_left_pending_names_the_lines_that_may_hold_a_copy_too() {
    let (p, writer, _) = with_a_stuck_payload();
    print_envelope(&p, writer);

    let (code, out, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("pending, not finished"), "{err}");
    let kept = err.lines().filter(|l| l.starts_with("kept 1 events "));
    assert_eq!(kept.count(), 1, "{err}");
}

/// I6: a damaged event may hold a copy no address names, so the purge
/// says so wherever a person or a program reads what it did.
#[test]
fn an_event_a_purge_cannot_read_is_said_counted_and_audited_and_stops_nothing() {
    let (p, writer) = with_a_run();
    let (home, store) = open(&p);
    drop(store);
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE events SET content = '{\"parinn_envelope' WHERE writer = ?1 AND seq = 3",
            [writer.to_string()],
        )
        .unwrap();

    let (code, out, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.contains("\n1 events could not be read to look for a copy"),
        "{out}"
    );
    let unread = counted(&p, "purge_event_unread");
    assert_eq!(unread.len(), 1, "{unread:?}");
    assert!(unread[0].starts_with("1 events a purge could not read"));
    let (_, out, _) = p.invoke(
        &["purge", "--range", &format!("{writer}:2-2"), "--json"],
        &DEV,
    );
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((&got["purged"], &got["unread"]), (&1.into(), &1.into()));
}

/// The next purge finishes a pending one first, even when it is refused
/// itself (ADM-07).
#[test]
fn a_purge_finishes_a_pending_one_before_its_own_work() {
    let (p, path) = with_residue();
    assert!(open(&p).1.purge_pending().unwrap());
    std::fs::remove_dir_all(&path).unwrap();
    let writer = writer_of(&p);

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!(code, EXIT_FAILURE, "nothing is left in the range: {err}");
    assert!(!open(&p).1.purge_pending().unwrap());
}
