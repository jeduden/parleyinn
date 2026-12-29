//! The tests of what `parinn purge` does to prompt commitments, and to
//! the lines that carry their prompt ids later (SEC-31, PRV-08).

use std::fs;

use serde_json::Value;

use super::*;
use crate::hook_handlers::tests::{hook, prompt_matched_twice, user_prompt_submit};
use crate::tests::owner_only_dirs;

/// Has the person make a backup of the home.
pub(crate) fn back_up(p: &Process) {
    let dir = p.dir.path().join("copy");
    let (code, _, err) = p.invoke(&["backup", "create", dir.to_str().unwrap()], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
}

/// PRV-08: the row of an erased prompt commitment is not damage. A line
/// that repeats its prompt id later is recorded as the conflict it is.
#[test]
fn a_line_repeating_a_purged_prompt_s_id_is_ingested_as_a_conflict_and_the_record_verifies() {
    let mut p = Process::new();
    let path = prompt_matched_twice(&mut p);
    let both = fs::read_to_string(&path).unwrap();
    let (first, _) = both.split_once('\n').unwrap();
    fs::write(&path, format!("{first}\n")).unwrap();
    let shown = path.display().to_string();
    let ingest = |p: &Process| p.invoke(&["ingest", "--path", &shown], &DEV);
    assert_eq!(ingest(&p).0, EXIT_OK);
    assert!(
        counted(&p, "prompt_match_conflicts").is_empty(),
        "it matched"
    );
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let writer = writer_of(&p);
    let (code, out, err) = p.invoke(
        &["purge", "--range", &format!("{writer}:1-1"), "--json"],
        &DEV,
    );
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(got["prompt_commitments"], 1);
    fs::write(&path, both).unwrap();

    let (code, _, err) = ingest(&p);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(counted(&p, "prompt_match_conflicts").len(), 1);
    let (code, out, _) = p.invoke(&["verify"], &DEV);
    assert_eq!(code, EXIT_OK, "{out}");
}

/// SEC-31: a prompt commitment recorded inside the time window goes with
/// its key, whether or not a line was ever matched to it. No backup is
/// named, as none ever holds one (PRV-08).
#[test]
fn a_time_window_holding_only_a_prompt_commitment_erases_it_and_the_audit_log_counts_it() {
    let mut p = Process::new();
    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "hello")
    });
    p.invoke(&["risk-acceptance", "record"], &DEV);
    back_up(&p);
    let window = ["purge", "--before", "2100-01-01"];

    let (code, out, err) = p.invoke(&window, &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(
        out,
        "purged no event: the scope holds none left\n1 prompt commitments erased\n"
    );
    assert!(open(&p).1.held_prompt_commitments().unwrap().is_empty());
    let entry = audited(&p).into_iter().find(|e| e.kind == "purge").unwrap();
    assert!(
        entry
            .detail
            .starts_with("purge of 1 prompt commitments (purged) by principal act "),
        "{}",
        entry.detail
    );
    assert!(entry.detail.ends_with(", selected by before 2100-01-01"));
    let (code, _, err) = p.invoke(&window, &DEV);
    assert_eq!(code, EXIT_FAILURE, "nothing is left");
    assert!(err.contains("no prompt commitment left to purge"), "{err}");
}

/// SEC-31, PRV-08: the JSON names no backup either when only prompt
/// commitments went, as no backup holds one.
#[test]
fn a_purge_of_only_a_prompt_commitment_gives_an_empty_list_of_backups_in_json() {
    let mut p = Process::new();
    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "hello")
    });
    p.invoke(&["risk-acceptance", "record"], &DEV);
    back_up(&p);

    let (code, out, _) = p.invoke(&["purge", "--before", "2100-01-01", "--json"], &DEV);

    assert_eq!(code, EXIT_OK, "{out}");
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (&got["purged"], &got["prompt_commitments"]),
        (&0.into(), &1.into())
    );
    assert_eq!(got["backups"], Value::Array(Vec::new()));
}

/// SEC-31: a payload no event references may be what an event a backup
/// holds says, left by a command cut short before it ran again, so a
/// purge that erases no event and removes one names every backup.
#[test]
fn a_purge_that_erases_no_event_but_removes_a_payload_lists_the_backups() {
    let mut p = Process::new();
    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "hello")
    });
    p.invoke(&["risk-acceptance", "record"], &DEV);
    back_up(&p);
    let payloads = p.parinn_home().join("payloads");
    owner_only_dirs(&payloads);
    let left = payloads.join("ab".repeat(32));
    fs::write(&left, "left").unwrap();
    #[cfg(unix)]
    crate::tests::set_mode(&left, 0o600);

    let (code, out, err) = p.invoke(&["purge", "--before", "2100-01-01", "--json"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (&got["purged"], &got["unreferenced_payloads"]),
        (&0.into(), &1.into())
    );
    assert_eq!(got["backups"].as_array().unwrap().len(), 1, "{out}");
}
