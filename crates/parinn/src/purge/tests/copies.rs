//! The tests of what `parinn purge` does to the copies of what it
//! erases, and to an event it cannot read (SEC-31).

use serde_json::Value;

use super::*;

/// A transcript line holding a recall result that names `address`.
fn recalling(address: &str) -> String {
    format!("{{\"parinn_envelope\":1,\"items\":[{{\"address\":\"{address}\"}}]}}\n")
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
    let refused = counted(&p, "repeat_of_purged_refused");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].starts_with("refused a line whose recall result names a purged event, in"),
        "{refused:?}"
    );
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
