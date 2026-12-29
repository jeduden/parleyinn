//! ENG-37: a stakeholder ruling settles a finding a reviewing agent
//! raised, and nothing else. The check runs `review-run` three times on
//! a blocking finding whose file does not change, so it is stalled, then
//! once more with a ruling on each finding: it must approve, each settled
//! finding a nit and none stalled. `scripts/review-verdict.sh` must come
//! to the same from the review outcome the third review kept as raised,
//! with no agent run (`reuse`). Both must count the lines of the comments
//! that start as a ruling that settled nothing, and say why (I6). A ruling on what a
//! review says of itself, an agent that did not run, must settle nothing.
//! And the review job must run `scripts/review-collect-comments.sh`,
//! hand the review the rulings it kept in the runner's temporary
//! directory, and scrub the review outcome as raised.

use std::fs;
use std::path::Path;

use review_gate::{APPROVE_VERDICT, BLOCKING, REQUEST_CHANGES_VERDICT, ReviewOutcome};
use review_run::findings::{self, RULING};
use review_run::rulings::{RAISED, Raised};
use serde_json::json;

use crate::Checkout;
use crate::review_answers::ruling_run;
use crate::review_previous::steps;
use crate::review_resume::{self, GAP, HEAD, ResumeHost};
use crate::review_runs;
use crate::review_workflow::load;

mod reuse;

use reuse::reuse_problems;

/// The workflow the check reads.
const WORKFLOW: &str = ".github/workflows/review.yml";
/// The job that runs the agents.
const JOB: &str = "review";
/// The flag that hands the review the collected rulings, in the runner's
/// own directory, which no agent may read (ENG-28).
const RULINGS: &str = "--rulings \"$RUNNER_TEMP/rulings.json\"";
/// How a step of that job runs the script that keeps them there.
const COLLECTS: &str = "\n        run: scripts/review-collect-comments.sh\n";
/// What a review says of the lines of [`rule_beside`]'s comments that
/// settled nothing: how many, and why, one of each kind (I6).
const IGNORED: &str = "rulings_ignored=4 (1 from no code owner, posted through an app or edited; \
                       1 not in the form of one; 1 naming no finding of this review; \
                       1 replaced by a later ruling on the same finding)";

/// What is wrong with how the checkout's review applies the
/// stakeholder's rulings, tried under `work`.
///
/// # Errors
///
/// Fails when a review cannot be run or read, or the workflow or a
/// script it runs cannot be read.
pub fn review_settles(checkout: &Checkout, work: &Path) -> Result<Vec<String>, String> {
    let flow = load(checkout, WORKFLOW)?;
    let Some(job) = flow.jobs.iter().find(|j| j.name == JOB) else {
        return Ok(vec![format!("{WORKFLOW} has no job {JOB}")]);
    };
    let mut problems = collecting_problems(&checkout.read(WORKFLOW)?);
    problems.extend(wiring_problems(&job.text));
    problems.extend(settling_problems(checkout, work)?);
    problems.extend(own_problems(checkout, work)?);

    Ok(problems)
}

/// Reads the file `rel` of the review in `dir`.
fn text(dir: &Path, rel: &str) -> Result<String, String> {
    let path = dir.join(rel);
    fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))
}

/// The outcome the review in `dir` wrote, read as the gate reads it.
pub(crate) fn outcome(dir: &Path) -> Result<ReviewOutcome, String> {
    let text = text(dir, review_run::OUTCOME)?;
    review_gate::parse_outcome(&text)
        .map_err(|e| format!("{}: {e}", dir.join(review_run::OUTCOME).display()))
}

/// Writes the stakeholder's comments `said`, the oldest first, and how
/// many others that start as a ruling were `refused`, to a file under
/// `work` as the collecting script keeps them; returns its path.
fn keep(work: &Path, said: &[String], refused: usize) -> Result<String, String> {
    let path = work.join("rulings.json");
    let comments: Vec<serde_json::Value> = said
        .iter()
        .enumerate()
        .map(|(at, body)| json!({"at": format!("2026-01-01T00:00:{at:02}Z"), "body": body}))
        .collect();
    let body = json!({"comments": comments, "refused": refused}).to_string();
    fs::write(&path, body).map_err(|e| format!("write {}: {e}", path.display()))?;

    Ok(path.display().to_string())
}

/// A ruling on the finding each of `handles` names.
fn rejecting(handles: &[String]) -> Vec<String> {
    handles
        .iter()
        .map(|h| format!("ruling: {h} rejected — it is wrong"))
        .collect()
}

/// Writes a ruling on each of `handles` to a file under `work` and
/// returns its path.
pub(crate) fn rule_on(work: &Path, handles: &[String]) -> Result<String, String> {
    keep(work, &rejecting(handles), 0)
}

/// [`rule_on`], beside one line of each kind that settles nothing in a
/// comment that starts as a ruling. The rulings on `handles` stand in one
/// comment, after a line in no form of one, which must not keep them from
/// settling.
fn rule_beside(work: &Path, handles: &[String]) -> Result<String, String> {
    let first = handles.first().map_or("", String::as_str);
    let mut said = vec![
        format!("ruling: {first} accepted — a later one replaces it"),
        "ruling: 0000000000000000 accepted — no review raised it".to_owned(),
    ];
    let mut last = vec!["ruling: settle the rest".to_owned()];
    last.extend(rejecting(handles));
    said.push(last.join("\n"));

    keep(work, &said, 1)
}

/// What is wrong with a review, and with one that reuses a review
/// outcome, given a ruling on each finding that stalled.
fn settling_problems(checkout: &Checkout, work: &Path) -> Result<Vec<String>, String> {
    let mut previous: Option<String> = None;
    let mut third = work.join("ruled0");
    for at in 0..3 {
        third = work.join(format!("ruled{at}"));
        ruling_run(checkout, &third, previous.as_deref(), &[])?;
        previous = Some(third.join(findings::FINDINGS).display().to_string());
    }
    let before = outcome(&third)?;
    let handles: Vec<String> = Raised::parse(&text(&third, RAISED)?)?
        .rulable
        .into_iter()
        .map(|r| r.handle)
        .collect();
    let mut problems = open_problems(&before, &handles);

    let rulings = rule_beside(work, &handles)?;
    let fourth = work.join("settled");
    let flag = format!("--rulings={rulings}");
    let said = ruling_run(checkout, &fourth, previous.as_deref(), &[flag])?;
    problems.extend(settled_problems("a review", &outcome(&fourth)?));
    problems.extend(counted_problems("a review", &said, handles.len()));
    let (reused, kept) = (work.join("reused"), third.join(review_run::REVIEW));
    let given = (rulings.as_str(), handles.len());
    problems.extend(reuse_problems(checkout, &reused, &kept, given)?);

    Ok(problems)
}

/// What is wrong with `outcome`, whose blocking findings stalled and that
/// no ruling settled: it must show each of `handles` and request changes.
fn open_problems(outcome: &ReviewOutcome, handles: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    if outcome.verdict != REQUEST_CHANGES_VERDICT
        || !outcome.findings.iter().any(|f| f.body.contains(RULING))
    {
        problems.push("a stalled finding no ruling settled does not request changes".to_owned());
    }
    if handles.is_empty()
        || !handles.iter().all(|h| {
            let shown = format!("[{h}] ");
            outcome.findings.iter().any(|f| f.body.starts_with(&shown))
        })
    {
        problems.push("a finding does not show the handle a ruling names it by".to_owned());
    }

    problems
}

/// What is wrong with `outcome`, that of `what` given a ruling on each of
/// its findings.
fn settled_problems(what: &str, outcome: &ReviewOutcome) -> Vec<String> {
    let mut problems = Vec::new();
    if outcome.verdict != APPROVE_VERDICT {
        problems.push(format!(
            "{what} whose every blocking finding a ruling settled does not approve"
        ));
    }
    if outcome.findings.iter().any(|f| f.body.contains(RULING)) {
        problems.push(format!("{what} still names a settled finding stalled"));
    }
    if !outcome
        .findings
        .iter()
        .all(|f| f.severity != BLOCKING && f.body.contains("] settled, "))
    {
        problems.push(format!("{what} does not list a settled finding as a nit"));
    }

    problems
}

/// What is wrong with what `what` tells the job summary, `said`, given
/// the comments [`rule_beside`] writes, whose rulings settle `settled`
/// findings.
fn counted_problems(what: &str, said: &str, settled: usize) -> Vec<String> {
    let settled = format!("settled={settled}");
    let says = |line: &str| said.lines().any(|l| l == line);
    if says(&settled) && says(IGNORED) {
        return Vec::new();
    }

    vec![format!(
        "{what} does not say in the job summary how many findings the rulings settled, or how \
         many lines of the comments that start as one settled nothing, and why: want {settled} and {IGNORED}, \
         got {said}"
    )]
}

/// What is wrong with a review one of whose specialists did not run,
/// given a ruling on everything it tracks.
fn own_problems(checkout: &Checkout, work: &Path) -> Result<Vec<String>, String> {
    let dir = work.join("own");
    let host = || ResumeHost {
        fail: Some(GAP),
        ..ResumeHost::default()
    };
    let mut flags = vec!["--breaker-fraction=1".to_owned()];
    review_runs::prepare(checkout, &dir)?;
    review_resume::run(&dir, host(), HEAD, &flags)?;
    let handles: Vec<String> = findings::parse(&text(&dir, findings::FINDINGS)?)?
        .iter()
        .map(|t| t.fid.handle())
        .collect();
    flags.push(format!("--rulings={}", rule_on(work, &handles)?));
    review_resume::run(&dir, host(), HEAD, &flags)?;

    Ok(own_outcome_problems(&outcome(&dir)?))
}

/// What is wrong with `outcome`, that of a review whose specialist
/// [`GAP`] did not run, whatever was ruled on: it must request changes
/// and name that specialist in a blocking finding.
fn own_outcome_problems(outcome: &ReviewOutcome) -> Vec<String> {
    let named = outcome
        .findings
        .iter()
        .any(|f| f.severity == BLOCKING && f.body.contains(GAP));
    if outcome.verdict == REQUEST_CHANGES_VERDICT && named {
        return Vec::new();
    }

    vec!["a ruling settled the finding on an agent that did not run, which no reviewing agent raised".to_owned()]
}

/// What is wrong with the order of the review job's steps in `workflow`,
/// the file as it stands: it must collect the stakeholder's comments
/// before it hands the review the rulings among them.
fn collecting_problems(workflow: &str) -> Vec<String> {
    let before = workflow.split(RULINGS).next().unwrap_or_default();
    if before.contains(COLLECTS) {
        return Vec::new();
    }

    vec!["the review job does not collect the stakeholder's comments before its review".to_owned()]
}

/// What is wrong with the review job's text `job`, the scripts its steps
/// run inlined.
#[must_use]
pub fn wiring_problems(job: &str) -> Vec<String> {
    let steps = steps(job);
    let has = |needles: &[&str]| {
        steps
            .iter()
            .any(|s| needles.iter().all(|needle| s.contains(needle)))
    };
    [
        (
            &["-p review-run -- --workdir", RULINGS][..],
            "the review is not given the stakeholder's rulings",
        ),
        (
            &["review-eval -- scrub", "--path review/raised.json"],
            "the review outcome as raised is not scrubbed of the Claude token",
        ),
    ]
    .into_iter()
    .filter(|(needles, _)| !has(needles))
    .map(|(_, why)| why.to_owned())
    .collect()
}

#[cfg(test)]
mod tests;
