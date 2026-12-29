use administration::home::Home;
use administration::node::Node;
use key::random::OsEntropy;
use record::id::Address;

use super::*;
use crate::tests::{DEV, Process, audited, break_the_audit_log, mend_the_audit_log};
use crate::{EXIT_FAILURE, EXIT_OK};

/// A started node, its store open and its first act noted.
fn started() -> (Process, Store, Node) {
    let p = Process::new();
    assert_eq!(p.invoke(&["pin", "add", "Run the tests"], &DEV).0, EXIT_OK);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();

    (p, store, node)
}

/// Records an act and what it owes, as a command killed right after its
/// transaction leaves them.
fn cut_short(store: &mut Store, node: &Node) -> Address {
    let owed = [owing("uninstall", &Act::CaptureOff)];

    administration::act::record(store, node, &Act::CaptureOff, &owed, &mut OsEntropy).unwrap()
}

/// How many entries of `act` the audit log holds.
fn entries_of(p: &Process, act: Address) -> usize {
    audited(p).iter().filter(|e| e.act == Some(act)).count()
}

fn settled(p: &Process, store: &mut Store) -> Result<(), String> {
    let mut out = Ok(());
    p.with_context(&DEV, |ctx| {
        out = settle(ctx, store).map_err(|e| e.to_string());
    });

    out
}

#[test]
fn an_act_cut_short_before_its_entry_gets_it_from_the_next_act() {
    let (p, mut store, node) = started();
    let act = cut_short(&mut store, &node);
    assert_eq!(entries_of(&p, act), 0);
    assert_eq!(still_owed(&store).unwrap().acts, [act.to_string()]);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_FAILURE);

    assert_eq!(p.invoke(&["pin", "add", "Ask first"], &DEV).0, EXIT_OK);

    let entries = audited(&p);
    let at = entries.iter().position(|e| e.act == Some(act)).unwrap();
    let said = (entries[at].operation.as_str(), entries[at].detail.as_str());
    assert_eq!(said, ("uninstall", "capture turned off"));
    assert_eq!(at, entries.len() - 2, "written before the next act's entry");
    assert_eq!(still_owed(&store).unwrap().acts, Vec::<String>::new());
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_OK);
}

#[test]
fn a_rebuild_and_an_ingest_write_the_entries_owed() {
    let (p, mut store, node) = started();
    for command in [&["rebuild"][..], &["ingest", "--all"]] {
        let act = cut_short(&mut store, &node);

        assert_eq!(p.invoke(command, &DEV).0, EXIT_OK, "{command:?}");

        assert_eq!(entries_of(&p, act), 1, "{command:?}");
    }
}

/// A kill between the entry and striking it off leaves it owed.
#[test]
fn an_entry_the_log_holds_already_is_struck_off_and_not_written_again() {
    let (p, mut store, node) = started();
    let act = cut_short(&mut store, &node);
    let owed = store.owed().unwrap();
    p.with_context(&DEV, |ctx| write(ctx, &owed).unwrap());
    assert_eq!((entries_of(&p, act), store.owed().unwrap().len()), (1, 1));

    settled(&p, &mut store).unwrap();

    assert_eq!((entries_of(&p, act), store.owed().unwrap().len()), (1, 0));
}

#[test]
fn an_audit_log_that_takes_no_entry_leaves_it_owed() {
    let (p, mut store, node) = started();
    let act = cut_short(&mut store, &node);
    break_the_audit_log(&p);

    let refused = settled(&p, &mut store).unwrap_err();

    let log = p.parinn_home().join("audit");
    let said = format!("{}: ", log.display());
    assert!(refused.starts_with(&said), "{refused}");
    assert_eq!(still_owed(&store).unwrap().acts, [act.to_string()]);
    mend_the_audit_log(&p);
    settled(&p, &mut store).unwrap();
    assert_eq!(entries_of(&p, act), 1);
}

/// The store fails to strike the entries off once the log holds them.
#[test]
fn entries_are_written_oldest_first_and_once_though_they_cannot_be_struck_off() {
    let (p, mut store, node) = started();
    let first = cut_short(&mut store, &node);
    let second = cut_short(&mut store, &node);
    let other = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    other
        .execute_batch(
            "CREATE TRIGGER stuck BEFORE DELETE ON audit_outbox
             BEGIN SELECT RAISE(ABORT, 'stuck'); END",
        )
        .unwrap();

    let refused = settled(&p, &mut store).unwrap_err();

    assert!(refused.contains("stuck"), "{refused}");
    assert_eq!((entries_of(&p, first), entries_of(&p, second)), (1, 1));
    let both = [first.to_string(), second.to_string()];
    assert_eq!(still_owed(&store).unwrap().acts, both);
    other.execute_batch("DROP TRIGGER stuck").unwrap();
    settled(&p, &mut store).unwrap();
    let noted: Vec<_> = audited(&p).iter().filter_map(|e| e.act).collect();
    assert_eq!(noted[noted.len() - 2..], [first, second]);
    assert_eq!((entries_of(&p, first), entries_of(&p, second)), (1, 1));
}

#[test]
fn an_act_that_owes_several_entries_is_named_once_and_gets_each() {
    let (p, mut store, node) = started();
    let entry = |range: &str| Owing {
        range: Some(range.to_owned()),
        selected: Some("run r-1".to_owned()),
        ..owing("purge", &Act::CaptureOff)
    };
    let copy = Owing {
        copy: true,
        ..entry("w:5-6")
    };
    let of_a_named_range = Owing {
        selected: None,
        range: Some("w:7-7".to_owned()),
        ..copy.clone()
    };
    let counted = Owing {
        range: None,
        count: Some(3),
        detail: "prompt commitments".to_owned(),
        ..entry("")
    };
    let owed = [entry("w:1-2"), copy, of_a_named_range, counted];
    let act =
        administration::act::record(&mut store, &node, &Act::CaptureOff, &owed, &mut OsEntropy)
            .unwrap();
    assert_eq!(still_owed(&store).unwrap().acts, [act.to_string()]);

    settled(&p, &mut store).unwrap();

    let details: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.act == Some(act))
        .map(|e| e.detail)
        .collect();
    let said = |what, chosen| format!("purge of {what} (purged) by principal act {act}, {chosen}");
    assert_eq!(
        details,
        [
            said("w:1-2", "selected by run r-1"),
            said("w:5-6", "as a copy of a purged event run r-1 selected"),
            said("w:7-7", "as a copy of a purged event"),
            said("3 prompt commitments", "selected by run r-1"),
        ]
    );
}

/// A purge whose erasure stands but which fails after it, here on a
/// payload file it cannot remove, still notes its act.
#[test]
fn a_purge_that_fails_after_its_erasure_gets_its_entry() {
    let p = Process::new();
    let transcript = p.transcript(&format!("{}\n", "x".repeat(9_000)));
    p.invoke(&["ingest", "--path", &transcript], &DEV);
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let writer = store.ingested_runs().unwrap()[0].writer;
    let payload = store.log(writer).unwrap()[0].payload.clone().unwrap();
    let path = p.parinn_home().join("payloads").join(&payload.name);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("inside")).unwrap();
    crate::tests::set_mode(&path.join("inside"), 0o700);
    crate::tests::set_mode(&path, 0o700);
    let range = format!("{writer}:1-1");

    let (code, _, err) = p.invoke(&["purge", "--range", &range], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(store.purge_pending().unwrap(), "the erasure stands");
    let mut noted = audited(&p);
    noted.retain(|e| e.kind == audit::entry::PURGE);
    assert_eq!(noted.len(), 1, "{noted:?}");
    let act = noted[0].act.unwrap();
    let said = format!("purge of {range} (purged) by principal act {act}");
    assert_eq!(noted[0].detail, said);
    assert_eq!(still_owed(&store).unwrap().acts, Vec::<String>::new());
}

/// What doctor says of `acts` and `purges`.
fn said(acts: &[String], purges: &[u64]) -> Vec<String> {
    let owing = StillOwed {
        acts: acts.to_vec(),
        purges: purges.to_vec(),
    };

    owing.findings()
}

#[test]
fn the_findings_count_the_acts_and_the_purges_and_are_none_without_one() {
    assert_eq!(said(&[], &[]), Vec::<String>::new());
    let one = said(&["w:1".to_owned()], &[7]);
    assert_eq!(one.len(), 2);
    assert!(one[0].starts_with("1 principal act is still owed its audit entry, "));
    assert!(one[0].ends_with(" writes: w:1"), "{one:?}");
    let purge = "1 purge under a retention policy is still owed its audit entries, ";
    assert!(one[1].starts_with(purge), "{one:?}");
    assert!(one[1].ends_with(" writes: purge 7"), "{one:?}");
    let two = said(&["w:1".to_owned(), "w:2".to_owned()], &[7, 9]);
    assert!(two[0].starts_with("2 principal acts are still owed their audit entry, "));
    let purges = "2 purges under a retention policy are still owed their audit entries, ";
    assert!(two[1].starts_with(purges), "{two:?}");
    assert!(two[1].ends_with(" writes: purge 7, purge 9"), "{two:?}");
}

/// OPS-07 asks for the address of every act that owes an entry.
#[test]
fn the_finding_names_every_act_however_many_there_are() {
    let acts: Vec<String> = (1..=50).map(|n| format!("w:{n}")).collect();

    let said = said(&acts, &[]).remove(0);

    let named = format!(" writes: {}", acts.join(", "));
    assert!(said.ends_with(&named), "{said}");
}

/// ADM-07, I6: two purges that erased as much under one policy each have
/// their entry, written once, whichever of them a kill cut short.
#[test]
fn two_purges_that_owe_the_same_count_each_get_their_entry_once() {
    let (p, mut store, node) = started();
    let entry = Owing {
        count: Some(3),
        detail: "prompt commitments".to_owned(),
        policies: vec!["retention_policy.*.user".to_owned()],
        ..owing("purge", &Act::CaptureOff)
    };
    for _ in 0..2 {
        let owed = |_| vec![entry.clone()];
        let device = node.device_writer();
        store
            .purge_unless_overtaken(device, &[], &[], &[], None, &owed)
            .unwrap();
    }
    let owed = store.owed().unwrap();
    assert_eq!(still_owed(&store).unwrap().purges, [1, 2]);
    p.with_context(&DEV, |ctx| write(ctx, &owed[..1]).unwrap());
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_FAILURE);

    settled(&p, &mut store).unwrap();

    assert_eq!(still_owed(&store).unwrap(), StillOwed::default());
    let said = |n| {
        format!(
            "purge of 3 prompt commitments (retention) by retention policy \
             retention_policy.*.user, as the store's purge {n}"
        )
    };
    let counted = crate::purge::tests::counted(&p, "retention_purged");
    assert_eq!(counted, [said(1), said(2)]);
}
