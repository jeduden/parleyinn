//! The deadline of a look for run ends (ENG-03).

use std::cell::Cell;

use super::*;

/// Has `tracker` look for the run ends of the harness session `s` once,
/// until `passed`.
fn look(
    held: &mut Held,
    tracker: &mut Tracker,
    passed: &dyn Fn() -> bool,
) -> Result<bool, IngestError> {
    let harness_sessions = BTreeSet::from(["s".to_owned()]);
    let Held { store, node, .. } = held;
    tracker.record(store, node, &harness_sessions, &mut OsEntropy, passed)
}

/// A deadline that has passed once asked more than `checks` times.
fn passing_after(checks: usize) -> impl Fn() -> bool {
    let left = Cell::new(checks);
    move || left.replace(left.get().saturating_sub(1)) == 0
}

#[test]
fn a_look_whose_deadline_passed_reads_nothing_and_says_so() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();

    let failed = look(&mut held, &mut tracker, &|| true).unwrap_err();

    assert!(matches!(failed, IngestError::DeadlinePassed), "{failed:?}");
    assert_eq!(
        failed.to_string(),
        "the deadline passed before all of it was read"
    );
    assert!(std::error::Error::source(&failed).is_none());
    assert_eq!(tracker.cost(), Cost::default());
}

#[test]
fn a_look_cut_off_at_any_check_records_nothing_and_the_next_goes_on() {
    for checks in 0..=4 {
        let mut held = Held::reported();
        let mut tracker = Tracker::default();
        assert!(look(&mut held, &mut tracker, &|| false).unwrap(), "waits");

        let cut = look(&mut held, &mut tracker, &passing_after(checks));

        let Err(e) = cut else {
            // Two runs' logs, the device seat's, and the append.
            assert_eq!(checks, 4);
            return;
        };
        assert!(matches!(e, IngestError::DeadlinePassed), "{e:?}");
        assert_eq!(held.ends(), [], "after {checks}");
        assert!(!look(&mut held, &mut tracker, &|| false).unwrap());
        assert_eq!((held.ends().len(), tracker.cost().events_read), (1, 3));
    }
    panic!("a look with time for four checks was cut off");
}

#[test]
fn looks_cut_off_after_a_page_each_get_through_a_long_record() {
    let mut held = Held::new();
    let main = held.ingest_reported("s");
    let more: Vec<NewEvent> = (3..=1000)
        .map(|n| line_event(n, &reply("s", None)))
        .collect();
    held.store.append(main, &more).unwrap();
    let device = held.node.device_writer();
    let other = |n| event(EventKind::CompletionEvent, json!({"n": n}));
    let others: Vec<NewEvent> = (0..1000).map(other).collect();
    held.store.append(device, &others).unwrap();
    let mut tracker = Tracker::default();

    // Each look asks once more than it reads pages of a log it finishes.
    let mut cut = 0;
    while let Err(e) = look(&mut held, &mut tracker, &passing_after(4)) {
        assert!(matches!(e, IngestError::DeadlinePassed), "{e:?}");
        cut += 1;
        assert!(cut < 20, "no look gets further");
    }

    assert!(cut > 1, "{cut}");
    assert_eq!(tracker.cost().events_read, 1001, "each event once");
    assert!(!look(&mut held, &mut tracker, &|| false).unwrap());
    assert_eq!(held.ends().len(), 1);
}

#[test]
fn run_ends_left_when_the_deadline_passes_are_recorded_by_the_next_look() {
    let mut held = many_reported(150);
    let mut tracker = Tracker::default();
    assert!(look(&mut held, &mut tracker, &|| false).unwrap(), "waits");
    let database = rusqlite::Connection::open(held.home.store()).unwrap();
    let recorded = "SELECT EXISTS (SELECT 1 FROM events WHERE kind = 'run_end')";

    // It passes once the first append, of a hundred, is in.
    let passed = || database.query_row(recorded, [], |r| r.get(0)).unwrap();
    let cut = look(&mut held, &mut tracker, &passed);

    assert!(matches!(cut, Err(IngestError::DeadlinePassed)), "{cut:?}");
    assert_eq!(held.ends().len(), 100);
    assert!(!look(&mut held, &mut tracker, &|| false).unwrap());
    let closed: BTreeSet<Address> = held.ends().iter().map(|e| e.last).collect();
    assert_eq!((held.ends().len(), closed.len()), (150, 150));
}

/// The run ends and spans of `held`, read until `passed`.
fn listed(held: &Held, passed: &dyn Fn() -> bool) -> Result<(Recorded, Read), IngestError> {
    let keys = held.keys();
    let ends = recorded(&held.store, &keys, passed)?;
    let read = spans(&held.store, &keys, &ends.ends, None, passed)?;

    Ok((ends, read))
}

#[test]
fn a_read_of_the_spans_cut_off_at_any_page_fails_and_with_time_reads_them_all() {
    let mut held = Held::new();
    let main = held.ingest_reported("s");
    let more: Vec<NewEvent> = (3..=300)
        .map(|n| line_event(n, &reply("s", None)))
        .collect();
    held.store.append(main, &more).unwrap();
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let whole = listed(&held, &|| false).unwrap();
    assert_eq!((whole.0.ends.len(), whole.1.spans.len()), (1, 3));

    // The device seat's log, then each of the two runs' logs twice, is
    // asked for past its end: 2, 3 and 2 pages, the last ones empty.
    let pages = 2 + 2 * (3 + 2);
    for checks in 0..pages {
        let cut = listed(&held, &passing_after(checks));

        assert!(matches!(cut, Err(IngestError::DeadlinePassed)), "{checks}");
    }
    assert_eq!(listed(&held, &passing_after(pages)).unwrap(), whole);
}
