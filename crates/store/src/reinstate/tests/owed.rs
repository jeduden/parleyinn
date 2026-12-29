//! The audit entries a backup restore's act owes the audit log, and those
//! the copy still owes its own (OPS-07).

use super::*;

/// An entry that says `detail`.
fn owing(detail: &str) -> Owing {
    Owing {
        operation: "backup restore".to_owned(),
        detail: detail.to_owned(),
        range: None,
        count: None,
        selected: None,
        copy: false,
        policies: Vec::new(),
    }
}

/// What owes each entry `store` owes, with what it says.
fn owed(store: &Store) -> Vec<(OwedBy, String)> {
    let owed = store.owed().unwrap().into_iter();

    owed.map(|o| (o.by, o.entry.detail)).collect()
}

/// An entry at `act` that says `detail`.
fn entry(act: Address, detail: &str) -> (OwedBy, String) {
    (OwedBy::Act(act), detail.to_owned())
}

#[test]
fn the_first_event_recorded_owes_each_entry_once_all_is_committed() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one"]);
    let mut home = home(&dir);
    let other = open(&dir, "home");
    let record = [recorded(91), recorded(92)];
    let entries = [owing("made"), owing("made too")];

    let appended = home
        .reinstate(
            &copy,
            &Reinstated::default(),
            device(),
            &record,
            &entries,
            |_| {
                assert_eq!(owed(&other), [], "nothing is owed before the commit");
                Ok::<_, StoreError>(())
            },
        )
        .unwrap();

    let act = appended[0];
    assert_eq!(act, Address::new(device(), seq(2)));
    let all = [entry(act, "made"), entry(act, "made too")];
    assert_eq!(owed(&home), all);
    assert_eq!(owed(&other), all);
}

#[test]
fn nothing_is_owed_of_a_backup_restore_that_is_rolled_back() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one"]);
    let mut home = home(&dir);
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 1, 1)],
    };
    let before = whole(&home);
    let mut seen = Vec::new();

    let refused = home.reinstate(
        &copy,
        &taken,
        device(),
        &[recorded(91)],
        &[owing("made")],
        |store| {
            seen = owed(store);
            Err(StoreError::PurgePending)
        },
    );

    assert!(refused.is_err());
    let act = Address::new(device(), seq(2));
    assert_eq!(seen, [entry(act, "made")], "it is owed with the act");
    assert_eq!(owed(&home), []);
    assert_eq!(whole(&home), before);
}

#[test]
fn what_the_copy_still_owes_its_own_audit_log_is_not_brought_over() {
    let dir = TempDir::new().unwrap();
    let mut source = open(&dir, "source");
    let there = source
        .append_owing(writer(1), &recorded(1), &[owing("of the copy")])
        .unwrap()
        .unwrap();
    let copy = copy_of(&dir, &source, "copy");
    assert_eq!(owed(&copy), [entry(there, "of the copy")]);
    let mut home = home(&dir);
    let here = home
        .append_owing(device(), &recorded(91), &[owing("of the home")])
        .unwrap()
        .unwrap();
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 1, 1)],
    };

    let appended = home
        .reinstate(
            &copy,
            &taken,
            device(),
            &[recorded(92)],
            &[owing("made")],
            fine,
        )
        .unwrap();

    assert!(home.event(there).unwrap().is_some(), "the act itself is");
    assert_eq!(
        owed(&home),
        [entry(here, "of the home"), entry(appended[0], "made")]
    );
}
