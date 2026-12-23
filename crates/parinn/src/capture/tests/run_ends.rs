//! Live ingest's record of run ends (LMK-01).

use super::*;

#[test]
fn run_ends_that_cannot_be_recorded_are_audited() {
    let f = Fixture::new();
    f.home.create().unwrap();
    let mut running = f.running(Some(HARNESS), None);

    // A home no node started in has no device seat to record them in.
    running.record_run_ends();

    assert_eq!(f.counted(), ["live_ingest_failed"]);
}
