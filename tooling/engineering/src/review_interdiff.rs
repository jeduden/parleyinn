//! ENG-47: a later round of a pull request's review reads only the files
//! whose diff changed. Each review keeps, beside its tracked findings,
//! `review/round.json`, the head it reviewed and a digest of each
//! file's diff, and `review/generalists.json`, each generalist's answer
//! and the dispatch it weighed under; the review job fetches the previous review's from the
//! same artifact as its findings with `scripts/review-previous.sh`, says
//! by git whether its head is an ancestor of this head, and hands both to
//! `review-run` as `--round`, `--round-ancestor` and `--carry`. `review-run` decides
//! the round from that record, the previous findings and the two diffs
//! alone, dispatches only the changed files' specialists with the open
//! findings on them to check again, carries the other open findings
//! marked carried, says its mode in the job summary, and follows an
//! interdiff round that leaves no open blocking finding with a full round
//! of the head in the same run. A generalist none of whose specialists is
//! dispatched, with no open finding of its own at a changed file, does not
//! run: its answer on the previous head stands, named as carried from that
//! head and counted; one that runs is handed its answer in its weighing
//! pack; one with no usable answer runs normally, named and counted. The
//! review gate never approves from an
//! interdiff round and names such an approval malformed. The checks read
//! the workflow and its scripts, and run the decision, `review-run`
//! with a stand-in for the `claude` command line, and the gate.

use std::collections::BTreeSet;

use review_gate::{APPROVE_VERDICT, Input, ReviewOutcome};
use review_run::findings::Tracked;
use review_run::findings::identity::Fid;
use review_run::interdiff::{Mode, Round, Why, decide, digests, follows_full, may_approve};

use crate::Checkout;
use crate::review_previous::steps;
use crate::review_workflow::load;

mod rounds;

pub use rounds::{
    Dropped, Fallback, First, Followed, Inter, Rerun, capped_problems, dropped_problems,
    fallback_problems, first_problems, followed_problems, full_problems, inter_problems,
    rerun_problems, round_problems,
};

/// The workflow the check reads.
pub const WORKFLOW: &str = ".github/workflows/review.yml";
/// The job that runs the agents.
const JOB: &str = "review";
/// The artifact name the findings and the round are kept under.
const UPLOAD_NAME: &str = "name: review-findings-pr-${{ steps.pull_head.outputs.number }}";

/// What is wrong with how the checkout's review decides and runs a later
/// round: its workflow and scripts, the decision, `review-run` on work
/// directories under `workdir`, and the gate.
///
/// # Errors
///
/// Fails when the workflow, or a script it runs, cannot be read.
pub fn interdiff_problems(
    checkout: &Checkout,
    workdir: &std::path::Path,
) -> Result<Vec<String>, String> {
    // The job text has each `run: scripts/<name>.sh` step's script inline.
    let flow = load(checkout, WORKFLOW)?;
    let Some(job) = flow.jobs.iter().find(|j| j.name == JOB) else {
        return Ok(vec![format!("{WORKFLOW} has no job {JOB}")]);
    };
    let mut problems = workflow_problems(&job.text);
    problems.extend(decision_problems());
    problems.extend(gate_problems());
    problems.extend(round_problems(checkout, workdir));

    Ok(problems)
}

/// What is wrong with the review job's text `job`: the fetch of the
/// previous round and its ancestry, the flags `review-run` is given, and
/// the scrub and the upload of the round beside the findings.
///
/// The job's text is the workflow as `review_workflow::load` reads it:
/// each `run: scripts/<name>.sh` step replaced by the script's text. So
/// the needles may live in `scripts/review-previous.sh` (the fetch) and
/// `scripts/review-scrub.sh` (the scrub), and a script that loses one
/// fails this check as the workflow would.
#[must_use]
pub fn workflow_problems(job: &str) -> Vec<String> {
    let steps = steps(job);
    let mut problems = Vec::new();
    let fetch = steps.iter().find(|s| {
        s.contains("previous select") && !s.contains("--of spend") && !s.contains("--of usage")
    });
    for (needle, why) in [
        (
            "round.json",
            "fetches no round record from the previous review's artifact",
        ),
        (
            "merge-base --is-ancestor",
            "does not ask git whether the previous head is an ancestor of this head",
        ),
        (
            "round_args=",
            "hands the review step no flags for the round record",
        ),
        (
            "--round-ancestor",
            "says nothing to review-run of whether the previous head is an ancestor",
        ),
        (
            "generalists.json",
            "fetches no generalists' answers from the previous review's artifact",
        ),
        (
            "--carry",
            "hands review-run no generalists' answers of the previous review",
        ),
    ] {
        if fetch.is_none_or(|s| !s.contains(needle)) {
            problems.push(format!("the step that fetches the previous findings {why}"));
        }
    }
    let review = steps
        .iter()
        .find(|s| s.contains("-p review-run -- --workdir"));
    if review.is_none_or(|s| !s.contains("$ROUND_ARGS") || !s.contains("outputs.round_args")) {
        problems.push("review-run is not given the previous round as --round".to_owned());
    }
    if !steps
        .iter()
        .any(|s| s.contains("review-eval -- scrub") && s.contains("--path review/round.json"))
    {
        problems.push("the round record is not scrubbed of the Claude token".to_owned());
    }
    if !steps
        .iter()
        .any(|s| s.contains("review-eval -- scrub") && s.contains("--path review/generalists.json"))
    {
        problems.push("the generalists' answers are not scrubbed of the Claude token".to_owned());
    }
    let upload = steps
        .iter()
        .find(|s| s.contains("upload-artifact") && s.contains(UPLOAD_NAME));
    if upload.is_none_or(|s| !s.contains("review/generalists.json")) {
        problems.push(
            "the step that uploads the tracked findings keeps no review/generalists.json beside them"
                .to_owned(),
        );
    }
    if upload.is_none_or(|s| !s.contains("review/round.json")) {
        problems.push(
            "the step that uploads the tracked findings keeps no review/round.json beside them"
                .to_owned(),
        );
    }

    problems
}

/// A blocking finding of the previous review on `path`.
fn blocking(path: &str) -> Tracked {
    Tracked {
        fid: Fid::new(path, vec![], "a long line hides a bug"),
        line: 3,
        severity: review_gate::BLOCKING.to_owned(),
        agent: "review-code".to_owned(),
        body: "a long line hides a bug".to_owned(),
        first_seen_run: "h".to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

/// The diff of file `path`, adding `body`, read against a base `index`
/// at the lines `place`.
fn diff_of(path: &str, body: &str, (index, place): (&str, &str)) -> String {
    format!(
        "diff --git a/{path} b/{path}\nindex {index}..222 100644\n--- a/{path}\n+++ b/{path}\n\
         @@ {place} @@\n ctx\n-old\n+{body}\n"
    )
}

/// What decides a round: `digests`, each file's digest of a
/// diff; `decide`, the choice of a mode from the
/// previous round, its open findings, whether its head is an ancestor and
/// this diff's digests; `follows`, whether a full round follows a
/// round that left so many blocking findings; `approves`, whether a round
/// may be approved from.
pub struct Rules<'a> {
    pub digests: &'a dyn Fn(&str) -> Digests,
    pub decide: Decide<'a>,
    pub follows: &'a dyn Fn(&Mode, usize) -> bool,
    pub approves: &'a dyn Fn(&Mode) -> bool,
}

/// The choice of a round's mode, as [`decide`] makes it.
pub type Decide<'a> = &'a dyn Fn(Option<&Round>, &[Tracked], bool, &Digests) -> Mode;

/// Each file's digest, by its path.
pub type Digests = std::collections::BTreeMap<String, String>;

/// What is wrong with how the round is decided: an interdiff round only
/// for a previous review that left an open blocking finding, whose head
/// is an ancestor and that kept digests; each of its files
/// dispatched or carried by whether its digest over added and
/// removed lines changed, a merge of main that altered no file changing
/// none and making a full round, which has nothing to dispatch; a full
/// round otherwise; and a full round following an interdiff
/// round that leaves nothing blocking.
#[must_use]
pub fn decision_problems() -> Vec<String> {
    decision_problems_with(&Rules {
        digests: &digests,
        decide: &|round, findings, ancestor, now| decide(round, findings, ancestor, now),
        follows: &follows_full,
        approves: &may_approve,
    })
}

/// [`decision_problems`] of `rules`.
#[must_use]
pub fn decision_problems_with(rules: &Rules) -> Vec<String> {
    let mut problems = Vec::new();
    let (here, there) = (("111", "-1,2 +1,2"), ("999", "-40,2 +44,2"));
    let before = (rules.digests)(&format!(
        "{}{}",
        diff_of("a.rs", "one", here),
        diff_of("b.rs", "two", here)
    ));
    let merged = (rules.digests)(&format!(
        "{}{}",
        diff_of("a.rs", "one", there),
        diff_of("b.rs", "TWO", there)
    ));
    let (a, b) = (
        before.get("a.rs").zip(merged.get("a.rs")),
        before.get("b.rs").zip(merged.get("b.rs")),
    );
    if a.is_none_or(|(x, y)| x != y) || b.is_none_or(|(x, y)| x == y) {
        problems.push("a digest changes with a merge of main that altered no line of the file, or stays when a line changed".to_owned());
    }
    let round = Round {
        head: "a".repeat(40),
        files: before,
    };
    let open = [blocking("a.rs")];
    let decide = rules.decide;
    for (case, mode, want) in [
        (
            "no previous round",
            decide(None, &open, true, &merged),
            "full",
        ),
        (
            "a head that is no ancestor",
            decide(Some(&round), &open, false, &merged),
            "full",
        ),
        (
            "no open blocking finding",
            decide(Some(&round), &[], true, &merged),
            "full",
        ),
        (
            "a merge of main that changed no file",
            decide(Some(&round), &open, true, &round.files),
            "full",
        ),
        (
            "an open blocking finding and an ancestor",
            decide(Some(&round), &open, true, &merged),
            "interdiff",
        ),
    ] {
        if mode.name() != want {
            problems.push(format!(
                "{case} is a {} round, not a {want} one",
                mode.name()
            ));
        }
    }
    problems.extend(files_problems(rules, &round, &open, &merged));
    problems.extend(follow_problems(rules, &round));

    problems
}

/// What is wrong with the files an interdiff round dispatches: of two
/// files, the one a merge of main left alone is carried with its open
/// findings, the one that changed is dispatched, and a file the pull
/// request no longer changes or newly changes is dispatched too.
fn files_problems(rules: &Rules, round: &Round, open: &[Tracked], merged: &Digests) -> Vec<String> {
    let mut problems = Vec::new();
    let mut now = merged.clone();
    now.insert("new.rs".to_owned(), "n".to_owned());
    now.remove("a.rs");
    let want: BTreeSet<String> = ["a.rs", "b.rs", "new.rs"].map(String::from).into();
    match (rules.decide)(Some(round), open, true, &now) {
        Mode::Interdiff(i) if i.dispatch == want => {}
        other => problems.push(format!(
            "an interdiff round dispatches {other:?}, not the changed, dropped and new files {want:?}"
        )),
    }
    let mut now = merged.clone();
    let Some(same) = round.files.get("b.rs") else {
        problems.push("the previous round kept no digest of b.rs".to_owned());
        return problems;
    };
    now.insert("b.rs".to_owned(), same.clone());
    now.insert("a.rs".to_owned(), "changed".to_owned());
    match (rules.decide)(Some(round), open, true, &now) {
        Mode::Interdiff(i) if i.carried.contains("b.rs") && !i.dispatch.contains("b.rs") => {}
        other => problems.push(format!(
            "a file whose digest is unchanged is not carried and left undispatched: {other:?}"
        )),
    }

    problems
}

/// What is wrong with when a full round follows: after an interdiff
/// round with no open blocking finding, and after nothing else, and with
/// what a round may be approved from.
fn follow_problems(rules: &Rules, round: &Round) -> Vec<String> {
    let now = [("a.rs".to_owned(), "2".to_owned())].into();
    let inter = (rules.decide)(Some(round), &[blocking("a.rs")], true, &now);
    let full = Mode::Full(Why::NoPrevious);
    let mut problems = Vec::new();
    if !(rules.follows)(&inter, 0) {
        problems.push(
            "an interdiff round that leaves no open blocking finding is not followed by a full round"
                .to_owned(),
        );
    }
    if (rules.follows)(&inter, 1) || (rules.follows)(&full, 0) {
        problems.push(
            "a full round follows a round that left an open blocking finding or was full"
                .to_owned(),
        );
    }
    if (rules.approves)(&inter) || !(rules.approves)(&full) {
        problems.push(
            "the gate may approve from an interdiff round, or not from a full one".to_owned(),
        );
    }

    problems
}

/// What parses an outcome and decides a review: the gate's.
pub struct Gate<'a> {
    pub parse: &'a dyn Fn(&str) -> Result<ReviewOutcome, review_gate::Error>,
    pub decide: &'a dyn Fn(&Input) -> Result<Option<review_gate::Review>, review_gate::Error>,
}

/// What is wrong with the review gate's refusal of an interdiff round's
/// approval: an outcome that approves and says it is an interdiff round
/// is malformed, to the reader and to the decision.
#[must_use]
pub fn gate_problems() -> Vec<String> {
    gate_problems_with(&Gate {
        parse: &review_gate::parse_outcome,
        decide: &review_gate::decide,
    })
}

/// [`gate_problems`] of `gate`.
#[must_use]
pub fn gate_problems_with(gate: &Gate) -> Vec<String> {
    let mut problems = Vec::new();
    let text = r#"{"verdict":"approve","summary":"s","findings":[],"interdiff":true}"#;
    match (gate.parse)(text) {
        Err(e) if e.to_string().contains("malformed review outcome") => {}
        other => problems.push(format!(
            "the gate does not name an approval from an interdiff round malformed: {other:?}"
        )),
    }
    let head = "b".repeat(40);
    let approving = Input {
        outcome: ReviewOutcome {
            verdict: APPROVE_VERDICT.to_owned(),
            summary: "s".to_owned(),
            interdiff: true,
            ..ReviewOutcome::default()
        },
        reviewed: head.clone(),
        head,
        ..Input::default()
    };
    match (gate.decide)(&approving) {
        Err(e) if e.to_string().contains("interdiff round") => {}
        other => problems.push(format!(
            "the gate decides an approval from an interdiff round: {other:?}"
        )),
    }

    problems
}

#[cfg(test)]
mod tests;
