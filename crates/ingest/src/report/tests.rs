use record::id::Seq;

use super::*;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn seat(n: u8) -> SeatId {
    SeatId::derive(&room(), &[n; 32])
}

fn room() -> RoomId {
    RoomId::derive(&[1; 32], &[1; 16])
}

fn run(n: u8, events: usize) -> RunReport {
    RunReport {
        writer: writer(n),
        seat: seat(n),
        agent_id: None,
        parent: None,
        events,
    }
}

fn unread(name: &str) -> UnreadSource {
    UnreadSource {
        name: name.to_owned(),
        why: "why".to_owned(),
    }
}

/// The address of the event the read `named` recorded that may hold a
/// copy.
fn copy(named: &str) -> Address {
    Address::new(writer(1), Seq::new(named.len() as u64).unwrap())
}

/// A report with every count at `n`, of the read `named`.
fn report(n: usize, named: &str, runs: Vec<RunReport>) -> Ingested {
    Ingested {
        writer: writer(1),
        seat: seat(1),
        room: room(),
        runs,
        events: n,
        generation: n as u64,
        new_generation: false,
        held: false,
        hold_started: false,
        released: n,
        references: n,
        conflicts: n,
        owners_chosen: n,
        redactions: [format!("{named} rule")].iter().collect(),
        scan_limited: n,
        unparsed: n,
        drifts: vec![format!("{named} drift")],
        redacted_path: format!("/{named}"),
        name: named.to_owned(),
        observations: n,
        matched: n,
        prompt_conflicts: n,
        not_attended: n,
        witnessed_repeats: n,
        unread_sources: vec![unread("both"), unread(named)],
        refused: n,
        recall_results_refused: n,
        possible_copies: vec![copy(named)],
        unchecked: n,
        index_gaps: vec![store::IndexGap {
            writer: writer(u8::try_from(n).unwrap()),
            class: store::GapClass::WriterUnindexed,
        }],
        index_gaps_unread: Some(named.to_owned()),
    }
}

#[test]
fn a_report_of_a_read_that_went_on_counts_what_the_read_before_it_recorded() {
    let mut earlier = report(1, "earlier", vec![run(1, 1), run(2, 4)]);
    earlier.new_generation = true;
    earlier.hold_started = true;
    let later = report(2, "later", vec![run(1, 2), run(3, 8)]);

    let found = Ingested {
        index_gaps_unread: None,
        ..later.clone()
    };
    let both = found.after(earlier.clone());
    let failed = both.index_gaps_unread.as_deref();
    assert_eq!(failed, Some("earlier"), "its lookup failed all the same");
    let both = later.clone().after(earlier);

    let mut want = report(3, "later", vec![run(1, 3), run(3, 8), run(2, 4)]);
    want.generation = 2;
    want.new_generation = true;
    want.hold_started = true;
    want.redactions = ["earlier rule", "later rule"].iter().collect();
    want.drifts = vec!["earlier drift".to_owned(), "later drift".to_owned()];
    want.possible_copies = vec![copy("earlier"), copy("later")];
    want.unread_sources = vec![unread("both"), unread("later"), unread("earlier")];
    want.index_gaps = later.index_gaps;
    assert_eq!(both, want);
}

/// I6: the first failure is why the ingest stopped, and the next is said
/// beside it.
#[test]
fn an_ingest_that_failed_reports_what_it_recorded_beside_its_failures() {
    let failed = |what: &str| IngestError::Waits {
        name: what.to_owned(),
    };
    let recorded = || report(1, "a", vec![run(1, 1)]);
    for (failures, beside) in [
        (vec![failed("first")], None),
        (vec![failed("first"), failed("next")], Some("next")),
        (["first", "next", "last"].map(failed).into(), Some("next")),
    ] {
        let IngestError::Partial {
            report,
            lines,
            source,
            follow_failure,
        } = ended(recorded(), 5, failures).unwrap_err()
        else {
            panic!("{beside:?}");
        };

        assert_eq!((*report, lines), (recorded(), 5));
        assert_eq!(source.to_string(), failed("first").to_string());
        let beside = beside.map(|what| failed(what).to_string());
        assert_eq!(follow_failure.map(|e| e.to_string()), beside);
    }
    assert_eq!(ended(recorded(), 5, Vec::new()).unwrap(), recorded());
}

/// A read cut short once `report` said what it recorded, of `lines`.
fn cut_short(report: Ingested, lines: usize) -> IngestError {
    IngestError::Partial {
        report: Box::new(report),
        lines,
        source: Box::new(IngestError::Store(store::StoreError::Overtaken)),
        follow_failure: None,
    }
}

#[test]
fn a_read_that_goes_on_after_one_cut_short_reports_both() {
    let first = || Cut::of(cut_short(report(1, "a", vec![run(1, 1)]), 5));
    let second = || report(2, "a", vec![run(1, 2)]);
    let both = second().after(report(1, "a", vec![run(1, 1)]));

    let whole = joined(first(), Ok(second())).unwrap();
    let cut_again = joined(first(), Err(cut_short(second(), 2))).unwrap_err();
    let alone = joined(None, Ok(second())).unwrap();

    assert_eq!(whole, both);
    let IngestError::Partial { report, lines, .. } = cut_again else {
        panic!("{cut_again}");
    };
    // The first read recorded one of the five lines and refused two, and
    // the second read the rest.
    assert_eq!((*report, lines), (both, 5));
    assert_eq!(alone, second());
}

#[test]
fn a_read_that_fails_outright_after_one_cut_short_still_reports_that_one() {
    let first = Cut::of(cut_short(report(1, "a", Vec::new()), 5));
    let gone = IngestError::Empty("/t/a.jsonl".into());

    let failed = joined(first, Err(gone)).unwrap_err();

    assert!(!failed.position_moved());
    let IngestError::Partial {
        report,
        lines,
        source,
        ..
    } = failed
    else {
        panic!("{failed}");
    };
    assert_eq!((report.events, lines), (1, 5));
    assert!(matches!(*source, IngestError::Empty(_)), "{source}");
    assert!(Cut::of(*source).is_none(), "it recorded nothing itself");
}
