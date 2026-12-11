use review_eval::component::Kind;
use review_eval::log::RunLog;
use review_eval::secret::REDACTED;
use review_gate::APPROVE_VERDICT;

use super::*;

/// A stand-in for the Claude token; never a real one.
const TOKEN: &str = "dummy-access-token-0123456789";

fn leaking_run() -> AgentRun {
    AgentRun {
        name: "lang-rust".to_owned(),
        kind: Kind::Specialist,
        failure: Some(format!("its run ended near {TOKEN}")),
        cut: Some(format!("cut near {TOKEN}")),
        log: RunLog {
            subtype: format!("x{TOKEN}"),
            answer: format!("outcome: none — {TOKEN}"),
            texts: vec![format!("env: {TOKEN}"), "clean".to_owned()],
            writes: vec![TOKEN.to_owned()],
            error: format!("API Error: near {TOKEN}"),
            ..RunLog::default()
        },
        parts: 2,
        failed_parts: vec![(1, format!("part {TOKEN}"))],
        partial: vec![(Some(2), format!("read near {TOKEN}"))],
        stated_nothing: vec![(None, format!("ended near {TOKEN}"))],
        ignored: vec![line()],
        unreadable: vec![line()],
        ..AgentRun::of(String::new(), Kind::Specialist, None, RunLog::default(), 1)
    }
}

/// A report line holding the token in its text and its why.
fn line() -> crate::reading::ReportLine {
    crate::reading::ReportLine {
        agent: "lang-rust".to_owned(),
        part: None,
        line: 1,
        text: format!("text {TOKEN}"),
        why: format!("why {TOKEN}"),
    }
}

#[test]
fn every_agent_written_field_of_a_run_is_scrubbed_and_counted() {
    let scrubber = Scrubber::new(&[TOKEN]);
    let mut runs = vec![leaking_run()];

    assert_eq!(scrub_runs(&scrubber, &mut runs), 14);

    let run = &runs[0];
    let all = format!("{run:?}");
    assert!(!all.contains(TOKEN), "{all}");
    assert_eq!(
        run.log.texts,
        [format!("env: {REDACTED}"), "clean".to_owned()]
    );
    assert_eq!(run.failed_parts, [(1, format!("part {REDACTED}"))]);
    assert_eq!(scrub_runs(&scrubber, &mut runs), 0);
}

#[test]
fn a_key_shaped_text_the_tree_holds_is_replaced_in_a_run_and_is_no_leak() {
    // Built at run time, so this file holds no text of the shape.
    let fixture = format!("sk-{}-api03-{}", "ant", "Ff42_-".repeat(6));
    let scrubber =
        Scrubber::new(&[TOKEN]).sparing(std::collections::BTreeSet::from([fixture.clone()]));
    let mut run = leaking_run();
    run.log.answer = format!("outcome: findings — tests.rs holds {fixture}");
    let mut runs = vec![run];

    // The token's fourteen places but for the answer, which holds the
    // tree's text and no token.
    assert_eq!(scrub_runs(&scrubber, &mut runs), 13);

    assert_eq!(
        runs[0].log.answer,
        format!(
            "outcome: findings — tests.rs holds {}",
            review_eval::secret::TREE_TEXT
        )
    );
}

#[test]
fn a_leak_makes_the_review_request_changes_with_a_named_blocking_finding() {
    let mut outcome = ReviewOutcome {
        verdict: APPROVE_VERDICT.to_owned(),
        summary: "All agents answered.".to_owned(),
        findings: Vec::new(),
        ..ReviewOutcome::default()
    };

    fail_closed(&mut outcome, 2);

    assert_eq!(outcome.verdict, REQUEST_CHANGES_VERDICT);
    assert_eq!(
        outcome.summary,
        format!("{}. All agents answered.", reason(2))
    );
    assert_eq!(outcome.findings.len(), 1);
    let finding = &outcome.findings[0];
    assert_eq!(finding.severity, BLOCKING);
    assert_eq!(finding.path, crate::outcome::REVIEW_PATH);
    assert_eq!(
        finding.body,
        "an agent's output contained the Claude token: 2 redacted from what the review \
         wrote; the token must be revoked and rotated, and nothing this review decided \
         is posted (ENG-28)"
    );
}

#[test]
fn the_reason_names_the_count_and_what_to_do() {
    assert_eq!(
        reason(1),
        "an agent's output contained the Claude token: 1 redacted; revoke and rotate it"
    );
}
