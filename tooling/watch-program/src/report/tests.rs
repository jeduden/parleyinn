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
fn every_reason_is_listed_once() {
    // A new reason fails to compile here until it has a place.
    let place = |reason| match reason {
        Reason::Failed => 0,
        Reason::Killed => 1,
        Reason::TimedOut => 2,
        Reason::HandedOpenFile => 3,
        Reason::ProcessLeftBehind => 4,
        Reason::ServiceCall => 5,
        Reason::IoUring => 6,
        Reason::HandleOpen => 7,
        Reason::SpecialFile => 8,
        Reason::TracedItself => 9,
        Reason::InputChanged => 10,
        Reason::EarlierBuild => 11,
        Reason::OtherCheckout => 12,
        Reason::TraceUnreadable => 13,
        Reason::EnvironmentUnreadable => 14,
    };

    assert!(ALL.into_iter().map(place).eq(0..ALL.len()));
}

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

#[test]
fn a_restricted_checks_report_names_no_file() {
    let mut report = FileAccessReport::default();
    report.opened.insert("/a".to_owned(), None);
    report.finish();

    let json = serde_json::to_value(RestrictedCheckReport::of(&report)).unwrap();

    let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["command", "complete", "environment", "not_stored"]);
}
