use super::*;
use crate::purge::tests::{filled, line, open, range, recorded, seq, writer};
use crate::purge::{INDEX, journal, pending_payloads};
use crate::{Disk, NewEvent};
use serde_json::json;
use std::path::Path;
use testkit::TempDir;

/// A disk that removes no payload.
struct Stuck;

impl Disk for Stuck {
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        crate::OsDisk.write_synced(path, bytes)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        crate::OsDisk.rename(from, to)
    }
    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        crate::OsDisk.sync_dir(dir)
    }
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        crate::OsDisk.read(path)
    }
    fn remove(&self, _: &Path) -> std::io::Result<()> {
        Err(std::io::Error::other("the disk is gone"))
    }
}

/// A line of `writer(1)` keyed by `n` whose content goes to the payload
/// store.
fn long(n: u64) -> NewEvent {
    NewEvent {
        content: json!({"text": "lorem ".repeat(2000)}),
        ..line(n, "")
    }
}

#[test]
fn a_store_that_never_purged_or_whose_purge_finished_holds_no_residue() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", "two"]);
    assert_eq!(store.residue().unwrap(), []);

    store
        .purge(writer(2), &[recorded(1)], &[range(2, 2)])
        .unwrap();

    assert_eq!(store.residue().unwrap(), []);
}

#[test]
fn payloads_a_purge_could_not_remove_are_named_by_address_and_removed_by_the_next_attempt() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);
    store.append(writer(1), &[long(2), long(3)]).unwrap();
    let unreferenced = "ab".repeat(32);
    let payloads = dir.path().join("payloads");
    std::fs::write(payloads.join(&unreferenced), "a copy").unwrap();
    let mut store = open(&dir).with_disk(Box::new(Stuck));

    let purged = store
        .purge(writer(2), &[recorded(1)], &[range(2, 3)])
        .unwrap();

    assert!(purged.finish_failure.is_some());
    assert_eq!(
        store.residue().unwrap(),
        [
            Residue::Payload(Some(Address::new(writer(1), seq(2)))),
            Residue::Payload(Some(Address::new(writer(1), seq(3)))),
            Residue::Payload(None),
            Residue::FreePages,
        ]
    );
    let pending = pending_payloads(&store.conn).unwrap();
    assert!(pending.contains(&unreferenced));
    assert!(pending.iter().all(|name| crate::payload::is_name(name)));
    let mut store = open(&dir);
    assert_eq!(store.finish_purge().unwrap().payloads, 3);
    assert_eq!(store.residue().unwrap(), []);
    assert_eq!(std::fs::read_dir(payloads).unwrap().count(), 0);
}

#[test]
fn the_residue_a_kill_left_is_named_ranges_first_in_seq_order() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one", "two", "three"]);
    store.purge(writer(2), &[], &[range(1, 3)]).unwrap();
    journal(&store.conn, VACUUM, "").unwrap();
    for seqs in ["3-3", "1-2"] {
        journal(&store.conn, INDEX, &format!("{}:{seqs}", writer(1))).unwrap();
    }

    let residue = store.residue().unwrap();

    let named: Vec<String> = residue.iter().map(ToString::to_string).collect();
    assert_eq!(
        named,
        [
            format!("the search index entries of {}:1-2", writer(1)),
            format!("the search index entries of {}:3-3", writer(1)),
            "free pages and write-ahead log frames of the store's files".to_owned(),
        ]
    );
}

#[test]
fn a_payload_is_named_by_its_address_never_by_its_file() {
    let at = Address::new(writer(1), seq(7));
    let name = "ab".repeat(32);

    assert_eq!(
        payload_of(&payload_target(&name, at)),
        (name.as_str(), Some(at))
    );
    assert_eq!(payload_of(&name), (name.as_str(), None));
    let damaged = format!("{name} no address");
    assert_eq!(payload_of(&damaged), (name.as_str(), None));
    assert_eq!(payload_of("no payload name"), ("no payload name", None));
    assert_eq!(
        Residue::Payload(Some(at)).to_string(),
        format!("the payload of {at}")
    );
    assert_eq!(
        Residue::Payload(None).to_string(),
        "a payload no event references"
    );
}

#[test]
fn a_later_purge_names_and_counts_no_payload_an_earlier_one_left_again() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);
    store.append(writer(1), &[long(2)]).unwrap();
    let mut store = store.with_disk(Box::new(Stuck));
    store.purge(writer(2), &[], &[range(2, 2)]).unwrap();
    let left = store.residue().unwrap();

    let second = store.purge(writer(2), &[], &[range(1, 1)]).unwrap();

    assert_eq!(second.unreferenced, 0);
    let payloads = |left: Vec<Residue>| -> Vec<Residue> {
        let payload = |r: &Residue| matches!(r, Residue::Payload(_));
        left.into_iter().filter(payload).collect()
    };
    let at = Address::new(writer(1), seq(2));
    assert_eq!(payloads(left), [Residue::Payload(Some(at))]);
    assert_eq!(
        payloads(store.residue().unwrap()),
        [Residue::Payload(Some(at))]
    );
}

#[test]
fn a_journalled_range_that_does_not_read_fails_the_residue_never_hides_it() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &["one"]);
    store.purge(writer(2), &[], &[range(1, 1)]).unwrap();
    journal(&store.conn, INDEX, "no range").unwrap();

    let failed = store.residue().unwrap_err().to_string();

    assert!(failed.contains("range of a pending purge"), "{failed}");
}
