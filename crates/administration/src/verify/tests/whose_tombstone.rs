//! Whose tombstone `parinn verify` lets explain an event without content
//! (ADM-07, RCL-06), in a record that holds other nodes' device seats.

use super::*;
use crate::purge::kept::{KeptAct, structural as structural_fields};
use crate::purge::{Tombstone, commitments_digest};
use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::KeyEvent;
use record::id::RoomId;
use store::Erase;

/// Another node, as this store holds it: its device key, its personal
/// room and its device seat's writer.
struct Other {
    key: DeviceKey,
    room: RoomId,
    device: WriterId,
}

/// Another node whose personal room is the `n`th, its device seat's log
/// beginning with its key's inception.
fn other_node(f: &mut Fixture, n: u8) -> Other {
    let key = DeviceKey::mint(&mut OsEntropy).unwrap();
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    let room = RoomId::derive(&[n; 32], &[n; 16]);
    let (seat, cert) = certified(&key, room, SeatKind::Device);
    let minted = KeyEvent::minted(&key, recovery.public()).unwrap();
    let log = [
        structural(EventKind::KeyEvent, minted.to_value()),
        structural(EventKind::CertificateRecord, record_of(&cert)),
    ];
    f.store
        .add_seat_and_append(&seat, seat.writer, &log)
        .unwrap();

    Other {
        key,
        room,
        device: seat.writer,
    }
}

/// The writer of a run seat of `other` in its room, holding one event.
fn run_of(f: &mut Fixture, other: &Other) -> WriterId {
    let (seat, cert) = certified(&other.key, other.room, SeatKind::Run);
    f.store
        .add_seat_and_append(&seat, seat.writer, &[new_event(7)])
        .unwrap();
    let record = structural(EventKind::CertificateRecord, record_of(&cert));
    f.store.append(other.device, &[record]).unwrap();

    seat.writer
}

fn certified(key: &DeviceKey, room: RoomId, kind: SeatKind) -> (StoredSeat, SeatCertificate) {
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(key, &seat, room, kind, false).unwrap();
    let stored = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room,
        certificate: cert.to_value(),
    };

    (stored, cert)
}

fn record_of(cert: &SeatCertificate) -> Value {
    json!({
        "certificate": cert.digest().to_hex(),
        "writer": cert.writer_id().to_string(),
        "seat": cert.seat_id().to_string(),
    })
}

fn structural(kind: EventKind, content: Value) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::Structural,
        content,
        ..new_event(9)
    }
}

/// The event of a tombstone over the first event of `writer`, valid in
/// count and digest, that keeps `acts`.
fn tombstone_over(f: &Fixture, writer: WriterId, acts: Vec<KeptAct>) -> NewEvent {
    let at = Address::new(writer, Seq::FIRST);
    let lost = f.store.event(at).unwrap().unwrap();
    let tombstone = Tombstone {
        writer,
        first: Seq::FIRST,
        last: Seq::FIRST,
        count: 1,
        reason: "purged".to_owned(),
        policy: None,
        commitments: commitments_digest(&[lost.link.header.commitment.to_string()]),
        acts,
    };

    structural(EventKind::Tombstone, tombstone.to_value())
}

/// Erases the first event of `writer` under a tombstone in the log of
/// `by` that keeps nothing of it.
fn purged_by(f: &mut Fixture, by: WriterId, writer: WriterId) {
    let event = tombstone_over(f, writer, Vec::new());
    let range = Erase {
        writer,
        first: Seq::FIRST,
        last: Seq::FIRST,
    };
    f.store.purge(by, &[event], &[range]).unwrap();
}

/// Asserts that `verify` fails at the first event of `writer`, its loss
/// unexplained.
fn assert_lost(f: &Fixture, writer: WriterId) {
    let err = verify(&f.store, &f.node.device().public()).unwrap_err();

    let room = f.store.seat(writer).unwrap().unwrap().room;
    let at = Address::new(writer, Seq::FIRST).full(&room);
    assert!(
        matches!(&err, VerifyError::Content { address, removed: true } if *address == at),
        "{err}"
    );
    assert_eq!(
        err.to_string(),
        format!("the content at {at} was removed, and no tombstone explains it")
    );
}

#[test]
fn another_node_s_tombstone_explains_no_loss_of_this_node_s_own_content() {
    let mut f = fixture();
    let other = other_node(&mut f, 2);
    let own = f.ingest.writer;
    verify(&f.store, &f.node.device().public()).unwrap();

    purged_by(&mut f, other.device, own);

    assert_lost(&f, own);
}

#[test]
fn the_same_tombstone_in_the_personal_room_s_device_seat_explains_it() {
    let mut f = fixture();
    other_node(&mut f, 2);
    let (device, own) = (f.node.device_writer(), f.ingest.writer);

    purged_by(&mut f, device, own);

    verify(&f.store, &f.node.device().public()).unwrap();
}

/// ADM-07, LANE-35: this node's tombstone keeps nothing of its create room
/// act, so the act derives no room, whatever another node's says it held.
#[test]
fn what_another_node_s_tombstone_keeps_of_this_node_s_act_is_not_read() {
    let mut f = fixture();
    let other = other_node(&mut f, 2);
    let seat = f
        .node
        .create_room(&f.home, &mut f.store, "release", &mut OsEntropy)
        .unwrap();
    let act = Address::new(seat.writer, Seq::FIRST);
    let content = f.store.event(act).unwrap().unwrap().content.unwrap();
    let device = f.node.device_writer();
    purged_by(&mut f, device, seat.writer);
    let kept = KeptAct {
        seq: Seq::FIRST,
        provenance: Provenance::Operator,
        fields: structural_fields(&content),
    };
    let named = tombstone_over(&f, seat.writer, vec![kept]);
    f.store.append(other.device, &[named]).unwrap();

    let report = verify(&f.store, &f.node.device().public()).unwrap();

    assert_eq!(report.void_create_room_acts, [act]);
}

#[test]
fn another_node_s_content_is_explained_by_a_tombstone_in_any_device_seat() {
    let mut f = fixture();
    let (other, third) = (other_node(&mut f, 2), other_node(&mut f, 3));
    for by in [other.device, third.device, f.node.device_writer()] {
        let run = run_of(&mut f, &other);

        purged_by(&mut f, by, run);

        verify(&f.store, &f.node.device().public()).unwrap();
    }
}

#[test]
fn a_tombstone_in_a_run_seat_explains_no_loss() {
    let mut f = fixture();
    let other = other_node(&mut f, 2);
    let [by, run] = [(); 2].map(|()| run_of(&mut f, &other));
    purged_by(&mut f, by, run);
    assert_lost(&f, run);

    let mut f = fixture();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let by = f
        .node
        .certify_run_seat(&mut f.store, &key, &mut OsEntropy)
        .unwrap()
        .writer;
    let own = f.ingest.writer;
    purged_by(&mut f, by, own);
    assert_lost(&f, own);
}

#[test]
fn a_tombstone_from_before_a_node_identity_change_explains_a_loss_after_it() {
    let mut f = fixture();
    let (device, own) = (f.node.device_writer(), f.ingest.writer);
    purged_by(&mut f, device, own);

    let node = moved(&mut f);

    verify(&f.store, &node.device().public()).unwrap();
}

#[test]
fn a_purged_record_whose_node_key_has_no_device_seat_still_fails_at_its_genesis() {
    let mut f = fixture();
    let (device, own) = (f.node.device_writer(), f.ingest.writer);
    purged_by(&mut f, device, own);
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();

    let err = verify(&f.store, &stranger.public()).unwrap_err();

    assert_eq!(
        err.to_string(),
        "no device seat of this node's device key holds its inception"
    );
}
