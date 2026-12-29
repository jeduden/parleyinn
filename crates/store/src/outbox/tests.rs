use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::Seq;
use serde_json::{Value, json};
use testkit::TempDir;

use super::*;
use crate::Erase;

fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn act(content: Value) -> NewEvent {
    NewEvent {
        kind: EventKind::PrincipalAct,
        provenance: Provenance::Operator,
        content,
        commitment_key: CommitmentKey::from_bytes([3; 32]),
        transcript_timestamp: None,
    }
}

fn owing(detail: &str) -> Owing {
    Owing {
        operation: "pin add".to_owned(),
        detail: detail.to_owned(),
        range: None,
        count: None,
        selected: None,
        copy: false,
    }
}

/// The act each owed entry is of, with what it says.
fn owed(store: &Store) -> Vec<(Address, String)> {
    let owed = store.owed().unwrap().into_iter();

    owed.map(|o| (o.act, o.entry.detail)).collect()
}

#[test]
fn an_act_owes_its_entry_until_it_is_struck_off_across_a_reopen() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    assert_eq!(store.owed().unwrap(), [], "no outbox is made yet");

    let first = store
        .append_owing(writer(), &act(json!({"act": "a"})), &[owing("one")])
        .unwrap()
        .unwrap();
    let second = store
        .append_owing(writer(), &act(json!({"act": "b"})), &[owing("two")])
        .unwrap()
        .unwrap();
    drop(store);

    let mut store = open(&dir);
    let all = [(first, "one".to_owned()), (second, "two".to_owned())];
    assert_eq!(owed(&store), all);
    assert_eq!(store.log(writer()).unwrap().len(), 2);
    let oldest = store.owed().unwrap().remove(0);
    store.strike_off(&oldest).unwrap();
    store.strike_off(&oldest).unwrap();
    assert_eq!(owed(&store), all[1..]);
}

#[test]
fn an_act_that_is_not_recorded_owes_nothing_and_one_not_owed_is_not_recorded() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let unencodable = act(json!({"n": u64::MAX}));
    assert!(
        store
            .append_owing(writer(), &unencodable, &[owing("one")])
            .is_err()
    );
    assert_eq!(store.owed().unwrap(), []);

    // An outbox that takes no row takes the act down with it.
    store
        .conn
        .execute_batch("CREATE TABLE audit_outbox (id INTEGER PRIMARY KEY)")
        .unwrap();
    assert!(
        store
            .append_owing(writer(), &act(json!({"act": "a"})), &[owing("one")])
            .is_err()
    );
    assert_eq!(store.log(writer()).unwrap().len(), 0);
}

#[test]
fn an_act_with_no_entry_owes_none_and_makes_no_outbox() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);

    let at = store
        .append_owing(writer(), &act(json!({"act": "a"})), &[])
        .unwrap();

    assert_eq!(at, Some(Address::new(writer(), Seq::FIRST)));
    assert!(!has_outbox(&store.conn).unwrap());
}

#[test]
fn a_purge_owes_its_act_s_entries_in_the_transaction_that_erases() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(), &[act(json!({"act": "a"}))]).unwrap();
    let erase = Erase {
        writer: writer(),
        first: Seq::FIRST,
        last: Seq::FIRST,
    };
    let entry = Owing {
        range: Some("w:1-1".to_owned()),
        selected: Some("run r-1".to_owned()),
        ..owing("content purged")
    };
    let copy = Owing {
        copy: true,
        ..entry.clone()
    };
    let counted = |beside: crate::Beside| Owing {
        count: Some(beside.prompt_commitments + 7),
        ..owing("prompt commitments")
    };
    let device = WriterId::derive(&[2; 32]);

    let done = store
        .purge_unless_overtaken(
            device,
            &[act(json!({"act": "purge"}))],
            &[erase],
            &[],
            None,
            &|beside| vec![entry.clone(), copy.clone(), counted(beside)],
        )
        .unwrap();

    let owed = store.owed().unwrap().into_iter();
    let owed: Vec<_> = owed.map(|o| (o.act, o.entry)).collect();
    let none = crate::Beside::default();
    let expected = [entry, copy, counted(none)].map(|e| (done.appended[0], e));
    assert_eq!(owed, expected);
}

/// I6: a count no row can hold is never owed as a smaller one.
#[test]
fn a_count_past_what_a_row_holds_is_not_owed() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let entry = Owing {
        count: Some(u64::MAX),
        ..owing("prompt commitments")
    };

    let err = store
        .append_owing(writer(), &act(json!({"act": "a"})), &[entry])
        .unwrap_err();

    assert!(matches!(err, StoreError::Sqlite(_)), "{err}");
    assert_eq!(store.head(writer()).unwrap(), None, "nothing is recorded");
}

/// I6: damage is said, never read as a purge that erased none.
#[test]
fn a_count_below_zero_fails_the_read() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store.conn.execute_batch(SCHEMA).unwrap();
    let act = Address::new(WriterId::derive(&[2; 32]), Seq::FIRST).to_string();
    let none = None::<String>;
    let row = params![act, "purge", "prompt commitments", none, -3, none, false];
    store.conn.execute(OWE, row).unwrap();

    let err = store.owed().unwrap_err().to_string();

    assert!(err.contains("-3"), "{err}");
}

#[test]
fn a_row_that_names_no_act_fails_the_read() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store.conn.execute_batch(SCHEMA).unwrap();
    store
        .conn
        .execute(
            OWE,
            params![
                "nowhere",
                "pin add",
                "x",
                None::<String>,
                None::<i64>,
                None::<String>,
                false
            ],
        )
        .unwrap();

    let err = store.owed().unwrap_err().to_string();

    assert!(err.contains("act of an owed audit entry"), "{err}");
}
