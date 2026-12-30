//! The same line recorded again, as a purge of one of its events finds
//! the others (SEC-31, REC-04, REC-07).

use super::*;
use store::{Place, Position};

/// A line of the harness session `session` under `uuid`.
fn said(n: u8, uuid: &str, session: &str, text: &str) -> NewEvent {
    let line = json!({"uuid": uuid, "sessionId": session, "promptId": session, "text": text});
    NewEvent {
        content: json!({"line": n, "text": line.to_string()}),
        ..line_of(n)
    }
}

fn line_of(n: u8) -> NewEvent {
    line(n, EventKind::TranscriptLine)
}

/// Appends to `writer` in `store`, from the transcript `name`, the line
/// `event` under `uuid`; its address.
fn place(store: &mut Store, writer: WriterId, name: &str, uuid: &str, event: &NewEvent) -> Address {
    let source = store.start_generation(&format!("/t/{name}"), "/t").unwrap();
    let place = Place {
        line: 1,
        offset: 0,
        length: 4,
        uuid: Some(uuid.to_owned()),
    };
    let position = Position {
        offset: 4,
        lines: 1,
        ..Position::start()
    };
    let event = std::slice::from_ref(event);
    let placed = store.append_lines(writer, event, &[place], &[false], source.id, &position);

    placed.unwrap()[0]
}

fn other() -> WriterId {
    WriterId::derive(&[9; 32])
}

/// Every range `plans` purge, first and last seq, by writer.
fn purged(plans: &[Plan]) -> Vec<(WriterId, u64, u64)> {
    let mut found: Vec<_> = plans
        .iter()
        .map(|p| (p.erase.writer, p.erase.first.get(), p.erase.last.get()))
        .collect();
    found.sort_unstable();

    found
}

#[test]
fn the_same_line_in_another_writer_goes_with_the_one_purged_whichever_that_is() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    place(&mut f.store, writer, "a", "u1", &said(5, "u1", "a", "hi"));
    place(&mut f.store, other(), "b", "u1", &said(6, "u1", "b", "hi"));
    let plan = |f: &Fixture, writer, n| {
        let planned = crate::purge::plan(&f.store, writer, seq(n), seq(n), &Reason::Purged);
        ready(planned.unwrap())
    };

    let of_owner = f.left(&[plan(&f, writer, 5)]);
    let of_fork = f.left(&[plan(&f, other(), 1)]);

    assert_eq!(purged(&of_owner.plans), [(other(), 1, 1)]);
    assert_eq!(purged(&of_fork.plans), [(writer, 5, 5)]);
    assert!(of_owner.plans[0].copy);
    assert_eq!(of_owner.possible, []);
}

/// I1: a conflict (REC-04) is no copy, so the purge leaves it.
#[test]
fn a_line_with_other_content_under_the_same_uuid_stays() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    place(&mut f.store, writer, "a", "u1", &said(5, "u1", "a", "hi"));
    place(&mut f.store, other(), "b", "u1", &said(6, "u1", "b", "bye"));
    let plan = ready(f.plan(5, 5));

    assert_eq!(f.left(&[plan]), Copies::default());
}

/// The recall results of a copy are copies as well, and so is the same
/// line as one of those.
#[test]
fn what_copies_a_copy_goes_whichever_kind_of_copy_each_is() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    place(&mut f.store, writer, "a", "u1", &said(5, "u1", "a", "hi"));
    let again = place(&mut f.store, other(), "b", "u1", &said(6, "u1", "b", "hi"));
    let recall = result(7, &[again]);
    place(&mut f.store, writer, "a", "u2", &recall);
    // Recorded under another class, so it is told by its line alone.
    let unclassed = NewEvent {
        provenance: Provenance::Web,
        ..recall
    };
    place(&mut f.store, other(), "b", "u2", &unclassed);
    let plan = ready(f.plan(5, 5));

    let left = f.left(&[plan]);

    let mut want = [(other(), 1, 2), (writer, 6, 6)];
    want.sort_unstable();
    assert_eq!(purged(&left.plans), want);
    assert_eq!(left.possible, []);
}

#[test]
fn the_same_line_goes_for_the_reason_the_one_purged_does() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    place(&mut f.store, writer, "a", "u1", &said(5, "u1", "a", "hi"));
    place(&mut f.store, other(), "b", "u1", &said(6, "u1", "b", "hi"));
    let aged = Reason::Retention {
        policy: "p".to_owned(),
    };
    let plan = ready(crate::purge::plan(&f.store, writer, seq(5), seq(5), &aged).unwrap());

    let copies = f.copies(&[plan]);

    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].tombstone.policy.as_deref(), Some("p"));
}

/// I6: a line whose text is no text, or that is gone, cannot be compared.
/// It stays, counted once, though the purge looks for a needle in it too.
#[test]
fn a_line_that_cannot_be_compared_stays_and_is_counted_unread_once() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    place(&mut f.store, writer, "a", "u1", &said(5, "u1", "a", "hi"));
    let odd = NewEvent {
        content: json!({"text": {"parinn_envelope": {}}}),
        ..line_of(6)
    };
    let long = said(7, "u1", "c", &"x".repeat(9_000));
    place(&mut f.store, other(), "b", "u1", &odd);
    place(&mut f.store, other(), "c", "u1", &long);
    std::fs::remove_dir_all(f.payloads()).unwrap();
    let plan = ready(f.plan(5, 5));

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();

    assert_eq!((done.erased, done.copies, done.unread), (1, 0, 2));
}

/// Another command that records the same line each time a purge draws a
/// key, `times` times.
struct Repeating(Store, usize);

impl key::random::Entropy for Repeating {
    fn fill<'b>(
        &mut self,
        bytes: &'b mut [MaybeUninit<u8>],
    ) -> Result<&'b mut [u8], key::KeyError> {
        if self.1 > 0 {
            self.1 -= 1;
            place(&mut self.0, other(), "b", "u1", &said(6, "u1", "b", "hi"));
        }
        OsEntropy.fill(bytes)
    }
}

#[test]
fn the_same_line_recorded_while_the_purge_is_planned_goes_with_it() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    place(&mut f.store, writer, "a", "u1", &said(5, "u1", "a", "hi"));
    let plan = ready(f.plan(5, 5));
    let mut repeating = Repeating(f.reopened(), 2);

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut repeating).unwrap();

    assert_eq!((done.erased, done.copies), (3, 2));
    let mut want = [(writer, 5, 5), (other(), 1, 2)];
    want.sort_unstable();
    assert_eq!(purged(&done.plans), want);
}

#[test]
fn a_store_that_cannot_look_for_the_same_line_fails_the_purge() {
    let mut f = fixture();
    let plan = ready(f.plan(1, 1));
    let damage = "DROP TABLE transcript_places";
    let path = f.home().store();
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(damage).unwrap();

    let failed = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy);

    let failure = failed.unwrap_err();
    assert!(
        matches!(failure, AdminError::Store(store::StoreError::Sqlite(_))),
        "{failure}"
    );
    assert!(f.store.log(f.ingest.writer).unwrap()[0].content.is_some());
}
