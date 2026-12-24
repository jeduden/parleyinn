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
pub(super) fn copy_with(dir: &TempDir, name: &str, texts: &[&str]) -> Store {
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
fn a_gap_in_the_copy_is_refused_though_the_hashes_chain_over_it() {
    let dir = TempDir::new().unwrap();
    let mut source = open(&dir, "source");
    let lines = [line("one", 1), line("two", 2)];
    source.append(writer(1), &lines).unwrap();
    source
        .conn
        .execute("UPDATE events SET seq = 3 WHERE seq = 2", [])
        .unwrap();
    let copy = copy_of(&dir, &source, "copy");

    let err = refused(&mut home(&dir), &copy, vec![range(writer(1), 1, 3)]);

    let after = Address::new(writer(1), seq(3));
    assert!(matches!(err, StoreError::NotNext { address } if address == after));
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

/// The payload name of the event under the commitment key of the byte
/// `key`.
fn payload_of(key: u8) -> String {
    name(&CommitmentKey::from_bytes([key; 32]))
}

/// A home whose device seat holds a payload under the key of the byte 2,
/// as the second event of a copy made by [`copy_with`] does.
fn home_with_payload_2(dir: &TempDir) -> Store {
    let mut home = home(dir);
    let held = line(&long("held"), 2);
    home.append(device(), &[held]).unwrap();
    assert_eq!(payload_files(&home)[0].0, PathBuf::from(payload_of(2)));
    home
}

#[test]
fn a_payload_under_a_name_this_store_holds_is_refused_and_the_held_one_stays() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", &long("crafted")]);
    let mut home = home_with_payload_2(&dir);

    let err = refused(&mut home, &copy, vec![range(writer(1), 1, 2)]);

    assert_eq!(
        err.to_string(),
        format!(
            "the payload of the copy's event {} has the name of one this store already holds",
            Address::new(writer(1), seq(2))
        )
    );
}

#[test]
fn an_inline_event_under_the_key_of_a_held_payload_leaves_it_alone() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", "two"]);
    let mut home = home_with_payload_2(&dir);
    let held = payload_files(&home);
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 1, 2)],
    };

    home.reinstate(&copy, &taken, device(), &[], fine).unwrap();

    assert_eq!(payload_files(&home), held);
}

#[test]
fn one_payload_name_for_two_events_of_the_copy_is_refused() {
    let dir = TempDir::new().unwrap();
    let mut source = open(&dir, "source");
    let twice = [line(&long("one"), 2), line(&long("two"), 2)];
    source.append(writer(1), &twice).unwrap();
    let copy = copy_of(&dir, &source, "copy");

    let err = refused(&mut home(&dir), &copy, vec![range(writer(1), 1, 2)]);

    let second = Address::new(writer(1), seq(2));
    assert!(matches!(err, StoreError::PayloadHeld { address } if address == second));
}

#[test]
fn a_payload_under_a_name_a_pending_purge_still_removes_is_refused() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", &long("crafted")]);
    let mut home = home_with_payload_2(&dir).with_disk(Broken::at("remove", 1));
    let held = Erase {
        writer: device(),
        first: seq(2),
        last: seq(2),
    };
    home.purge(device(), &[], &[held]).unwrap_err();
    assert!(home.purge_pending().unwrap());

    let err = refused(&mut home, &copy, vec![range(writer(1), 1, 2)]);

    let crafted = Address::new(writer(1), seq(2));
    assert!(matches!(err, StoreError::PayloadHeld { address } if address == crafted));
    assert!(home.finish_purge().unwrap().vacuumed);
    assert_eq!(payload_files(&home), []);
}

#[test]
fn a_payload_file_no_event_names_is_written_over() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", &long("two")]);
    let mut home = home(&dir);
    let payloads = dir.path().join("home/payloads");
    fs::create_dir_all(&payloads).unwrap();
    fs::write(payloads.join(payload_of(2)), "a crash left this").unwrap();
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 1, 2)],
    };

    home.reinstate(&copy, &taken, device(), &[], fine).unwrap();

    assert_eq!(home.log(writer(1)).unwrap(), copy.log(writer(1)).unwrap());
    assert_eq!(payload_files(&home), payload_files(&copy));
}

#[test]
fn a_writer_held_here_in_an_unsupported_segment_is_refused() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", "two"]);
    let mut home = home_with(&dir, &["one"]);
    home.conn
        .execute(
            "UPDATE segments SET format_version = 2 WHERE writer = ?1",
            [writer(1).to_string()],
        )
        .unwrap();

    let err = refused(&mut home, &copy, vec![range(writer(1), 2, 2)]);

    assert!(matches!(err, StoreError::UnsupportedSegment(s) if s.writer == writer(1)));
}

#[test]
fn an_event_of_the_copy_with_its_key_or_its_content_alone_is_corrupt() {
    for lost in ["content", "commitment_key"] {
        let dir = TempDir::new().unwrap();
        let mut source = open(&dir, "source");
        source.append(writer(1), &[line("one", 1)]).unwrap();
        source
            .conn
            .execute(&format!("UPDATE events SET {lost} = NULL"), [])
            .unwrap();
        let copy = copy_of(&dir, &source, "copy");

        let err = refused(&mut home(&dir), &copy, vec![range(writer(1), 1, 1)]);

        assert_eq!(
            err.to_string(),
            format!(
                "the stored event {} is corrupt: its content and commitment key stand together",
                Address::new(writer(1), seq(1))
            )
        );
    }
}
