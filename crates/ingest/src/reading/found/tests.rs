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
        Found::Redaction("a_key".to_owned()),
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
        chosen: BTreeSet::from([(writer(1), writer(2))]),
        conflicts: times,
        redactions: vec!["a_key".to_owned(); times],
        scan_limited: times,
        unparsed: times,
        drifts: vec!["a drift".to_owned(); times],
    }
}

#[test]
fn a_whole_ingest_counts_what_it_found_of_every_line() {
    let mut found = Findings::default();
    all_of(0, &mut found);
    all_of(3, &mut found);

    assert_eq!(found.tally(None), counted(&[0, 3]));
}

#[test]
fn one_cut_short_counts_what_it_found_up_to_the_last_line_it_recorded() {
    let found = || {
        let mut found = Findings::default();
        all_of(0, &mut found);
        all_of(2, &mut found);
        found
    };

    assert_eq!(found().tally(Some(0)), Tally::default());
    // The second line comes after two events: it waits for a third.
    assert_eq!(found().tally(Some(2)), counted(&[0]));
    assert_eq!(found().tally(Some(3)), counted(&[0, 2]));
}
