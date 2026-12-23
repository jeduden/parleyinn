use super::*;

const ALL: [Reason; 15] = [
    Reason::Failed,
    Reason::Killed,
    Reason::TimedOut,
    Reason::HandedOpenFile,
    Reason::ProcessLeftBehind,
    Reason::ServiceCall,
    Reason::IoUring,
    Reason::HandleOpen,
    Reason::SpecialFile,
    Reason::TracedItself,
    Reason::InputChanged,
    Reason::EarlierBuild,
    Reason::OtherCheckout,
    Reason::TraceUnreadable,
    Reason::EnvironmentUnreadable,
];

#[test]
fn every_reason_is_named_as_the_report_writes_it() {
    for reason in ALL {
        let written = serde_json::to_value(reason).unwrap();

        assert_eq!(written, reason.name());
    }
}

#[test]
fn a_failed_run_is_still_completely_tracked() {
    let mut report = FileAccessReport::default();
    report.refuse(Reason::Failed, "exit 1");
    report.finish();

    assert!(report.complete);
}

#[test]
fn a_hidden_open_leaves_the_tracking_incomplete() {
    let mut report = FileAccessReport::default();
    report.refuse(Reason::IoUring, "pid 1");
    report.finish();

    assert!(!report.complete);
}

#[test]
fn only_a_failed_run_a_changed_input_and_another_checkout_are_completely_tracked() {
    for reason in ALL {
        let complete = matches!(
            reason,
            Reason::Failed | Reason::InputChanged | Reason::OtherCheckout
        );

        assert_eq!(reason.breaks_tracking(), !complete, "{}", reason.name());
    }
}
