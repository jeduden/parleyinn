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
    assert_eq!(acts(&store).unwrap(), [act.to_string()]);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_FAILURE);

    assert_eq!(p.invoke(&["pin", "add", "Ask first"], &DEV).0, EXIT_OK);

    let entries = audited(&p);
    let at = entries.iter().position(|e| e.act == Some(act)).unwrap();
    let said = (entries[at].operation.as_str(), entries[at].detail.as_str());
    assert_eq!(said, ("uninstall", "capture turned off"));
    assert_eq!(at, entries.len() - 2, "written before the next act's entry");
    assert_eq!(acts(&store).unwrap(), Vec::<String>::new());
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
    let owed = store.owed().unwrap().remove(0);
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

    assert!(settled(&p, &mut store).is_err());

    assert_eq!(acts(&store).unwrap(), [act.to_string()]);
    mend_the_audit_log(&p);
    settled(&p, &mut store).unwrap();
    assert_eq!(entries_of(&p, act), 1);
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
        selected: None,
        copy: true,
        ..entry("w:5-6")
    };
    let counted = Owing {
        range: None,
        count: Some(3),
        detail: "prompt commitments".to_owned(),
        ..entry("")
    };
    let owed = [entry("w:1-2"), copy, counted];
    let act =
        administration::act::record(&mut store, &node, &Act::CaptureOff, &owed, &mut OsEntropy)
            .unwrap();
    assert_eq!(acts(&store).unwrap(), [act.to_string()]);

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
            said("w:5-6", "as a copy of a purged event"),
            said("3 prompt commitments", "selected by run r-1"),
        ]
    );
}

#[test]
fn the_finding_counts_the_acts_and_is_none_without_one() {
    assert_eq!(finding(&[]), None);
    let one = finding(&["w:1".to_owned()]).unwrap();
    assert!(one.starts_with("1 principal act is still owed its audit entry, "));
    assert!(one.ends_with(" writes: w:1"), "{one}");
    let two = finding(&["w:1".to_owned(), "w:2".to_owned()]).unwrap();
    assert!(two.starts_with("2 principal acts are still owed their audit entry, "));
}
