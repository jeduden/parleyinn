use std::collections::BTreeMap;

use record::chain::{causal_order, check_heads};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::{NewEvent, Store};

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// A store to which each writer of `turns` appended one event, in turn.
fn appended(dir: &TempDir, turns: &[u8]) -> Store {
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    for (n, turn) in (1..).zip(turns) {
        let event = NewEvent {
            kind: EventKind::UnparsedLine,
            provenance: Provenance::Unparsed,
            content: json!({"n": n}),
            commitment_key: CommitmentKey::from_bytes([n; 32]),
            transcript_timestamp: None,
        };
        store.append(writer(*turn), &[event]).unwrap();
    }

    store
}

/// The writers and seqs the next event of writer `n` would cite.
fn next_cites(store: &Store, n: u8) -> Vec<(WriterId, u64)> {
    to_cite(&store.conn, writer(n))
        .unwrap()
        .iter()
        .map(|s| (s.address.writer, s.address.seq.get()))
        .collect()
}

#[test]
fn a_head_an_event_already_cites_is_not_cited_again() {
    let dir = TempDir::new().unwrap();
    // Writer 2's event cites writer 1's.
    let store = appended(&dir, &[1, 2]);

    assert_eq!(next_cites(&store, 3), [(writer(2), 1)]);
    assert_eq!(next_cites(&store, 2), [], "its own event cites it");
}

#[test]
fn a_head_beyond_the_one_cited_is_cited() {
    let dir = TempDir::new().unwrap();
    // Writer 2's event cites writer 1's first; writer 1's second cites
    // writer 2's.
    let store = appended(&dir, &[1, 2, 1]);

    assert_eq!(next_cites(&store, 3), [(writer(1), 2)]);
    assert_eq!(next_cites(&store, 2), [(writer(1), 2)]);
    assert_eq!(next_cites(&store, 1), []);
}

#[test]
fn every_event_follows_all_appended_before_it_though_each_is_cited_at_most_once() {
    let dir = TempDir::new().unwrap();
    let turns = [1, 2, 3, 1, 4, 4, 2, 5, 3, 1, 5, 2];
    let store = appended(&dir, &turns);

    let record: BTreeMap<WriterId, Vec<_>> = (1..=5)
        .map(|n| {
            let log = store.log(writer(n)).unwrap();
            (writer(n), log.into_iter().map(|s| s.link).collect())
        })
        .collect();

    assert_eq!(check_heads(&record), Ok(()));
    let mut held = BTreeMap::new();
    let appended: Vec<Address> = turns
        .iter()
        .map(|n| {
            let next = held.entry(*n).or_insert(0);
            *next += 1;
            Address::new(writer(*n), seq_of(*next).unwrap())
        })
        .collect();
    // Only a record whose every event follows the one before it has
    // the order of its appends as its one causal order.
    assert_eq!(causal_order(&record), Ok(appended));
    let mut cited: Vec<Address> = record
        .values()
        .flatten()
        .flat_map(|l| l.header.heads.iter().map(|s| s.address))
        .collect();
    let all = cited.len();
    cited.sort();
    cited.dedup();
    assert_eq!(cited.len(), all, "an event is cited twice");
}
