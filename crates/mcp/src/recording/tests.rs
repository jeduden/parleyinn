use super::*;
use serde_json::json;

#[test]
fn every_text_in_the_arguments_and_every_name_is_redacted() {
    let redact = |t: &str| {
        let rules: Vec<String> = t.matches("secret").map(|_| "rule".to_owned()).collect();
        let limited = t == "x secret";
        (t.replace("secret", "[R]"), rules, limited)
    };
    let arguments = json!({
        "query": "a secret",
        "any_of": ["secret", 3, {"secret": "x secret"}],
        "k": 5,
        "flag": true,
        "none": null,
    });

    let mut found = Found::default();

    let out = redacted(&arguments, &redact, &mut found);

    assert_eq!(
        out,
        json!({
            "query": "a [R]",
            "any_of": ["[R]", 3, {"[R]": "x [R]"}],
            "k": 5,
            "flag": true,
            "none": null,
        })
    );
    assert_eq!(found.rules.len(), 4, "one rule for each redaction");
    assert_eq!(found.limited, 1, "one text reached the scan limit");
}

#[test]
fn only_a_refused_read_and_an_event_left_out_are_failed_reads() {
    let (tool, cause) = ("event_search", String::from("the store: gone"));
    let what = Unread::Record;
    let failed = [
        Note::Unread {
            tool,
            what,
            cause: cause.clone(),
        },
        Note::EventLeftOut {
            tool,
            cause: cause.clone(),
        },
    ];
    let other = [
        Note::Truncated(tool),
        Note::Extended {
            tool,
            scope: "room",
        },
        Note::NotRecorded(tool),
        Note::ScopeRefused(tool),
        Note::RecordGap(tool),
        Note::LabelsFailed { tool, cause },
        Note::PinCandidateRefused("text too long"),
        Note::PinCandidateNotRecorded,
        Note::Redacted("rule".to_owned()),
        Note::RedactionLimited,
    ];

    assert!(failed.iter().all(Note::is_failed_read), "{failed:?}");
    assert!(!other.iter().any(Note::is_failed_read), "{other:?}");
}
