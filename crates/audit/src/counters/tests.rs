use std::num::NonZeroUsize;

use record::digest::Digest;

use super::*;
use crate::entry::{Counter, Entry, Kind, Occurrence};

fn degraded(counter: Counter) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Rejected,
        counter,
        operation: "hook UserPromptSubmit",
        detail: "not a JSON object",
    }
}

fn entries(occurrences: &[Occurrence]) -> Vec<Entry> {
    let mut prev = Digest::ZERO;
    let mut out = Vec::new();
    for (n, o) in (1..).zip(occurrences) {
        let e = Entry::next(o, n, 0, prev).unwrap();
        prev = e.hash;
        out.push(e);
    }
    out
}

#[test]
fn no_entry_counts_nothing() {
    let c = counts(&[], None);
    assert_eq!(c, Counts::default());
    assert!(!c.risen());
}

#[test]
fn each_counter_counts_the_entries_that_name_it() {
    let c = counts(
        &entries(&[
            degraded(Counter::HookRejected),
            degraded(Counter::HookPanicked),
            degraded(Counter::HookRejected),
        ]),
        None,
    );
    let want: BTreeMap<String, u64> =
        [("hook_panicked".into(), 1), ("hook_rejected".into(), 2)].into();
    assert_eq!(c.total, want);
    assert_eq!(c.since_ack, want);
    assert!(c.risen());
}

#[test]
fn a_counter_rises_by_the_number_of_cases_an_entry_stands_for() {
    let omitted = |count| Occurrence::Counted {
        kind: Kind::Dropped,
        counter: Counter::RestorePinOmitted,
        operation: "hook SessionStart",
        count: NonZeroUsize::new(count).unwrap(),
        detail: "pins omitted over the pin budget",
    };
    let all = entries(&[omitted(3), degraded(Counter::HookRejected), omitted(2)]);

    let c = counts(&all, Some((1, all[0].hash)));

    let total = [
        ("hook_rejected".into(), 1),
        ("restore_pin_omitted".into(), 5),
    ];
    assert_eq!(c.total, total.into());
    let since_ack = [
        ("hook_rejected".into(), 1),
        ("restore_pin_omitted".into(), 2),
    ];
    assert_eq!(c.since_ack, since_ack.into());
}

#[test]
fn an_acknowledgement_starts_the_rise_again_and_keeps_the_totals() {
    let both = entries(&[
        degraded(Counter::HookRejected),
        degraded(Counter::McpPanicked),
    ]);
    let c = counts(&both[..1], Some((1, both[0].hash)));
    assert_eq!(c.total, [("hook_rejected".into(), 1)].into());
    assert!(c.since_ack.is_empty());
    assert!(!c.risen());

    let c = counts(&both, Some((1, both[0].hash)));
    assert_eq!(c.total.len(), 2);
    assert_eq!(c.since_ack, [("mcp_panicked".into(), 1)].into());
    assert!(c.risen());

    let c = counts(&both, Some((0, Digest::ZERO)));
    assert_eq!(c.since_ack.len(), 2);
}

#[test]
fn an_acknowledgement_covers_nothing_once_its_entry_is_not_in_the_log() {
    let before = entries(&[
        degraded(Counter::HookRejected),
        degraded(Counter::HookRejected),
    ]);
    // The log was replaced, and its numbering began again: entry 2 is
    // no longer the entry the acknowledgement named.
    let after = entries(&[
        degraded(Counter::McpPanicked),
        degraded(Counter::HookPanicked),
    ]);
    let c = counts(&after, Some((2, before[1].hash)));
    assert_eq!(c.since_ack, c.total);
    assert_eq!(c.since_ack.len(), 2);
    let c = counts(&after[..1], Some((2, after[1].hash)));
    assert_eq!(c.since_ack.len(), 1);
}
