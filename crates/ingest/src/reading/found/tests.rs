use super::*;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// One of each finding, of the line planned after `before` events.
fn all_of(before: usize, into: &mut Findings) {
    for found in [
        Found::Refused,
        Found::RecallResultRefused,
        Found::PossibleCopy,
        Found::Unchecked,
        Found::WitnessedRepeat,
        Found::Released,
        Found::Reference,
        Found::Chosen(writer(1), writer(2)),
        Found::Conflict,
        Found::Redactions(["a_key"].iter().collect()),
        Found::ScanLimited,
        Found::Unparsed,
        Found::Drift("a drift".to_owned()),
    ] {
        into.add(before, found);
    }
}

/// What [`all_of`] the lines planned after each of `before` events adds
/// up to.
fn counted(before: &[usize]) -> Tally {
    let times = before.len();
    Tally {
        refused: times,
        recall_results_refused: times,
        possible_copies: before.to_vec(),
        unchecked: times,
        witnessed_repeats: times,
        released: times,
        references: times,
        conflicts: times,
        redactions: vec!["a_key"; times].iter().collect(),
        scan_limited: times,
        unparsed: times,
        drifts: vec!["a drift".to_owned(); times],
    }
}

/// What `found` adds up to of the first `landed` lines, or of all.
fn tally(found: Findings, landed: Option<usize>) -> Tally {
    let mut tally = Tally::default();
    found.tally(landed, &mut tally);

    tally
}

#[test]
fn a_whole_ingest_counts_what_it_found_of_every_line() {
    let mut found = Findings::default();
    all_of(0, &mut found);
    all_of(3, &mut found);

    assert_eq!(tally(found, None), counted(&[0, 3]));
}

#[test]
fn the_findings_of_each_window_add_up() {
    let mut both = Tally::default();
    for before in [0, 3] {
        let mut found = Findings::default();
        all_of(before, &mut found);
        found.tally(None, &mut both);
    }

    assert_eq!(both, counted(&[0, 3]));
}

#[test]
fn one_cut_short_counts_what_it_found_up_to_the_last_line_it_recorded() {
    let found = || {
        let mut found = Findings::default();
        all_of(0, &mut found);
        all_of(2, &mut found);
        found
    };

    assert_eq!(tally(found(), Some(0)), Tally::default());
    // The second line comes after two events: it waits for a third.
    assert_eq!(tally(found(), Some(2)), counted(&[0]));
    assert_eq!(tally(found(), Some(3)), counted(&[0, 2]));
}

#[test]
fn the_repeat_owners_of_a_transaction_are_those_of_its_own_lines() {
    let mut found = Findings::default();
    all_of(0, &mut found);
    all_of(2, &mut found);

    let chosen = BTreeSet::from([(writer(1), writer(2))]);
    for (events, owners) in [
        (0..1, chosen.clone()),
        (1..2, BTreeSet::new()),
        (1..3, chosen),
    ] {
        assert_eq!(found.chosen(&events), owners, "{events:?}");
    }
}

#[test]
fn items_in_line_order_are_cut_to_the_events_a_transaction_covers() {
    let items = [0, 2, 2, 5];

    for (events, cut) in [
        (0..2, &items[..1]),
        (2..3, &items[1..3]),
        (3..5, &[]),
        (0..6, &items),
    ] {
        assert_eq!(within(&items, &events, |i| *i), cut, "{events:?}");
    }
}
