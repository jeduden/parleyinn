//! What a backup restore refuses, or fails at, and that it then leaves
//! the store as it was.

use super::*;

/// Reinstates `ranges` alone, which has to fail and to leave `home` as
/// it was; gives back why.
fn refused(home: &mut Store, copy: &Store, ranges: Vec<Reinstate>) -> StoreError {
    let taken = Reinstated {
        seats: Vec::new(),
        ranges,
    };
    let before = whole(home);

    let err = home
        .reinstate(copy, &taken, device(), &[recorded(91)], fine)
        .unwrap_err();

    assert_eq!(whole(home), before);
    err
}

/// A copy, in `dir`, of a store whose writer 1 holds `texts`, each under
/// the commitment key of its seq.
fn copy_with(dir: &TempDir, name: &str, texts: &[&str]) -> Store {
    let mut source = open(dir, &format!("{name} source"));
    let lines: Vec<NewEvent> = texts.iter().zip(1..).map(|(t, n)| line(t, n)).collect();
    source.append(writer(1), &lines).unwrap();

    copy_of(dir, &source, name)
}

/// A home that holds `texts` of writer 1, reinstated from a copy.
fn home_with(dir: &TempDir, texts: &[&str]) -> Store {
    let held = copy_with(dir, "held", texts);
    let mut home = home(dir);
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 1, texts.len() as u64)],
    };
    home.reinstate(&held, &taken, device(), &[], fine).unwrap();
    home
}

#[test]
fn a_range_past_a_gap_is_refused_and_changes_nothing() {
    let dirs = [TempDir::new().unwrap(), TempDir::new().unwrap()];
    let copy = copy_with(&dirs[0], "copy", &["one", "two", "three"]);
    let mut none_held = home(&dirs[0]);
    let mut one_held = home_with(&dirs[1], &["one"]);

    let first = refused(&mut none_held, &copy, vec![range(writer(1), 2, 3)]);
    let later = refused(&mut one_held, &copy, vec![range(writer(1), 3, 3)]);

    assert_eq!(
        first.to_string(),
        format!(
            "the copy's event {} does not follow the newest event this store holds of its writer",
            Address::new(writer(1), seq(2))
        )
    );
    let past = Address::new(writer(1), seq(3));
    assert!(matches!(later, StoreError::NotNext { address } if address == past));
}

#[test]
fn a_range_that_overlaps_held_events_is_refused_and_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let texts = ["one", &long("two"), "three"];
    let copy = copy_with(&dir, "copy", &texts);
    let mut home = home_with(&dir, &texts[..2]);

    let err = refused(&mut home, &copy, vec![range(writer(1), 2, 3)]);

    let held = Address::new(writer(1), seq(2));
    assert!(matches!(err, StoreError::NotNext { address } if address == held));
}

#[test]
fn a_range_that_chains_to_another_history_is_refused_and_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["another", "two"]);
    let mut home = home_with(&dir, &["one"]);

    let err = refused(&mut home, &copy, vec![range(writer(1), 2, 2)]);

    let next = Address::new(writer(1), seq(2));
    assert!(matches!(err, StoreError::NotNext { address } if address == next));
}

#[test]
fn a_range_the_copy_does_not_hold_whole_is_refused_and_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", "two"]);
    let mut home = home(&dir);

    let past = refused(&mut home, &copy, vec![range(writer(1), 1, 3)]);
    let unknown = refused(&mut home, &copy, vec![range(writer(2), 1, 1)]);

    assert_eq!(
        past.to_string(),
        format!(
            "the copy holds no event {} in a supported segment",
            Address::new(writer(1), seq(3))
        )
    );
    let none = Address::new(writer(2), seq(1));
    assert!(matches!(unknown, StoreError::NotInCopy { address } if address == none));
}
