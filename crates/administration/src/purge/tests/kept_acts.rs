//! What the tombstones keep of purged principal acts, read with the acts
//! still held (ADM-07).

use super::*;

#[test]
fn purged_and_held_acts_are_read_together_in_seq_order() {
    let mut f = fixture();
    let first = take(&mut f, &pin_add("r"));
    let got = selected(&f, &Scope::Room(f.node.personal_room()));
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();
    let second = take(&mut f, &pin_add("r"));
    let device = f.node.device_writer();
    let damaged = NewEvent {
        content: json!({"not": "a tombstone"}),
        ..line(7, EventKind::Tombstone)
    };
    f.store.append(device, &[damaged]).unwrap();

    let acts = kept_by(&f.store, device).acts(&f.store, device).unwrap();

    let seqs: Vec<Seq> = acts.iter().map(|(seq, _)| *seq).collect();
    assert_eq!(seqs, [first.seq, second.seq]);
    assert_eq!(acts[0].1.get("text"), None);
    assert_eq!(acts[1].1["text"], "keep it small");
}

/// I5, I6: a purged act may be a quarantine, so one no tombstone keeps
/// fails the read, and one purged since the tombstones were read is kept.
#[test]
fn a_purged_act_reads_from_a_newer_tombstone_and_fails_the_read_without_one() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let act = {
        let add = quarantine(&f);
        take(&mut f, &add)
    };
    let (before, without) = (kept_by(&f.store, device), KeptActs::read(&f.store, &[]));
    let got = selected(&f, &Scope::Room(f.node.personal_room()));
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();

    let read = before.acts(&f.store, device).unwrap();
    let unkept = without.unwrap().acts(&f.store, device);

    assert_eq!(
        read.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
        [act.seq]
    );
    assert_eq!(read[0].1["act"], "quarantine_add");
    assert!(
        matches!(unkept, Err(crate::AdminError::Node(why)) if why.contains("no tombstone")),
        "{unkept:?}"
    );
}

/// I6: what is asked for by its address fails too, where nothing keeps it.
#[test]
fn a_purged_act_no_tombstone_keeps_fails_the_read_of_its_address() {
    let mut f = fixture();
    let act = {
        let add = quarantine(&f);
        take(&mut f, &add)
    };
    let room = f.node.personal_room();
    let got = selected(&f, &Scope::Room(room));
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();
    let read = |f: &Fixture, room| crate::purge::kept::principal_acts_at(&f.store, room, &[act]);

    assert_eq!(read(&f, room).unwrap()[&act]["act"], "quarantine_add");
    let elsewhere = RoomId::derive(&[9; 32], &[9; 16]);
    let unkept = read(&f, elsewhere);
    assert!(
        matches!(unkept, Err(crate::AdminError::Node(why)) if why.contains("no tombstone")),
        "{unkept:?}"
    );
}
