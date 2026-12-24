use administration::home::Home;
use record::digest::RecordDigest;
use record::id::{Seq, WriterId};
use store::Segment;

use super::*;
use crate::tests::{DEV, Process, audited};

fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

fn refused_for(reason: SegmentRefusalReason) -> RefusedSegment {
    RefusedSegment {
        segment: Segment {
            writer: writer(),
            first: Seq::FIRST,
            last: Seq::FIRST,
            format_version: 1,
            closed: true,
        },
        digest: RecordDigest::ZERO,
        reason,
    }
}

/// What `run` has audited, by counter and detail, and what it says.
fn said(run: impl FnOnce(&Context, &mut Vec<u8>)) -> (Vec<(String, String)>, String) {
    let (p, mut err) = (Process::new(), Vec::new());
    p.with_context(&DEV, |ctx| run(ctx, &mut err));
    let entries = audited(&p).into_iter();

    (
        entries.map(|e| (e.counter.unwrap(), e.detail)).collect(),
        String::from_utf8(err).unwrap(),
    )
}

/// The run's name is this node's own text, and a harness chose it (SEC-06).
#[test]
fn a_cause_is_said_with_nothing_a_terminal_would_act_on() {
    let cause = Refusal::QuarantinedRun {
        run: "r\u{1b}[2J".to_owned(),
        writer: writer(),
    };

    let (counted, err) = said(|ctx, err| causes(ctx, "refused", std::slice::from_ref(&cause), err));

    let detail = format!("{} {}", cause.detail(), writer());
    assert_eq!(counted, [("backup_restore_failed".to_owned(), detail)]);
    assert!(
        err.starts_with("parinn backup restore: refused:\n  run r<U+001B>[2J is"),
        "{err:?}"
    );
}

#[test]
fn a_segment_is_counted_as_claimed_only_when_it_is() {
    let [claims, second] = [
        SegmentRefusalReason::ClaimsWriterOfThisNode,
        SegmentRefusalReason::SecondEventAtOneSeq,
    ]
    .map(|reason| said(|ctx, err| claimed(ctx, &refused_for(reason), err)));

    let detail = format!(
        "refused a segment that claims a writer of this node, and every later one of that \
         writer {}:1-1",
        writer()
    );
    let counted = vec![("segment_refused".to_owned(), detail)];
    assert_eq!(claims, (counted, String::new()));
    assert_eq!(second, (Vec::new(), String::new()));
}

/// A whole refusal exits 3 with a refused segment and 1 without one.
#[test]
fn a_whole_refusal_exits_by_whether_a_segment_is_refused() {
    let p = Process::new();
    p.configure("");
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let cause = [Refusal::OtherSeat { writer: writer() }];
    let segment = [refused_for(SegmentRefusalReason::ClaimsWriterOfThisNode)];
    let whole = |segments: &[RefusedSegment]| {
        p.with_context(&DEV, |ctx| {
            super::whole(ctx, &store, (&cause, segments, &[]), &mut Vec::new()).unwrap()
        })
    };

    assert_eq!(
        (whole(&[]), whole(&segment)),
        (EXIT_FAILURE, EXIT_INTEGRITY)
    );
}

#[test]
fn second_events_without_an_entry_are_said_by_their_number() {
    let said = |unaudited| {
        let mut err = Vec::new();
        second_events_unaudited(unaudited, &mut err);
        String::from_utf8(err).unwrap()
    };

    assert_eq!(said(0), "");
    assert_eq!(
        said(2),
        "parinn backup restore: audit the refusal: the audit log took no entry for 2 of the \
         second events at one seq\n"
    );
}
