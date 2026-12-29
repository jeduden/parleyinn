//! What the review's runner does with a line it cannot read, in three
//! parts, each one requirement's sentences ([`Part`]). The gate holds no
//! tree, so it reads a cited id by its shape alone; the runner, which
//! reads the SRS, keeps a specialist's finding that cites an id no
//! requirement or invariant has in its report at its place, in no form,
//! for its generalist to weigh, beside the finding it keeps, lists it
//! in `review/ignored.json` and counts it in the summary (ENG-40). A
//! generalist's finding line the runner cannot read is named in a
//! blocking finding, never dropped as prose (ENG-41). A specialist's
//! run that was paid for is not run again though a line of its log
//! names no file and line, and the gate, run on what `review-run`
//! wrote, posts the request for changes rather than failing (ENG-39).
//! The check runs `review-run` on a work directory with a stand-in for
//! the `claude` command line whose specialist states such lines on every
//! run and whose generalist answers such a line, and requires of each
//! part it is given what that part holds.

use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use review_eval::host::{Command, Host, Output};

use crate::Checkout;
use crate::review_runs::agent_of;

/// The specialist the check runs.
pub const SPECIALIST: &str = "lang-rust";
/// The generalist that weighs it.
pub const GENERALIST: &str = "review-code";
/// The id the specialist cites, which no requirement or invariant has.
pub const UNKNOWN_ID: &str = "ENG-999";
/// The specialist's finding citing [`UNKNOWN_ID`], which the review
/// keeps at its place in no form.
pub const UNKNOWN_FINDING: &str = "src/a.rs:1 — if not addressed: a hook panics — ENG-999";
/// A line at the forms' template place, which names no file and line.
pub const PLACELESS: &str = "path:line — if not addressed: a copied form — I9";
/// A finding the specialist states beside the one citing [`UNKNOWN_ID`],
/// citing an invariant, which stays in its report.
pub const KNOWN_FINDING: &str = "src/b.rs:2 — if not addressed: a panic stops the hook — I9";
/// The finding line the generalist answers, its place unreadable.
pub const UNREAD: &str = "src/a.rs:x — blocking — an unwrap — lang-rust";
/// What the summary says of the one line kept in no form.
pub const COUNTED: &str =
    "Kept at its place in no form, for its generalist to weigh as it states: 1 line";

/// A part of the check, each holding `review-run` to one requirement's
/// sentences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// ENG-40: the specialist's finding citing [`UNKNOWN_ID`] is kept in
    /// its report at its place in no form, beside [`KNOWN_FINDING`],
    /// listed in `review/ignored.json` and counted in the summary.
    Report,
    /// ENG-41: the generalist's finding line [`UNREAD`] is named in a
    /// blocking finding, so the review requests changes.
    Weighing,
    /// ENG-39: the specialist, paid for though [`PLACELESS`] names no
    /// file and line, runs once, and the gate posts the request for
    /// changes rather than failing.
    Runs,
}

impl Part {
    /// Every part, in the order the check names their problems.
    pub const ALL: [Self; 3] = [Self::Report, Self::Weighing, Self::Runs];
}

/// A stand-in for the `claude` command line: the specialist states
/// [`UNKNOWN_FINDING`], [`KNOWN_FINDING`] and [`PLACELESS`] and answers
/// its outcome line on every run, each run's prompt kept; the generalist
/// answers [`UNREAD`] and a closing sentence.
#[derive(Debug, Default)]
pub struct RefusalHost {
    prompts: Mutex<Vec<String>>,
}

impl RefusalHost {
    /// The prompt of each specialist run, in the order they started.
    #[must_use]
    pub fn prompts(&self) -> Vec<String> {
        self.prompts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Host for RefusalHost {
    fn run(&self, command: &Command) -> Result<Output, String> {
        if let Some(out) = crate::review_runs::version(command) {
            return Ok(out);
        }
        let agent = agent_of(command);
        if agent == SPECIALIST {
            let prompt = command.args.get(1).cloned().unwrap_or_default();
            self.prompts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(prompt);
        }
        let (text, result) = if agent == GENERALIST {
            let answer = format!("{UNREAD}\n{agent} finds its scope sound.");
            (answer.clone(), answer)
        } else {
            (
                format!("{UNKNOWN_FINDING}\n{KNOWN_FINDING}\n{PLACELESS}"),
                "outcome: findings — one finding.".to_owned(),
            )
        };
        let log = command
            .stdout_to
            .as_deref()
            .ok_or("the run logs to no file")?;
        let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null, "message": {
            "id": "m", "model": "claude-haiku-5-5", "usage": {},
            "content": [{"type": "text", "text": text}]}});
        let line = serde_json::json!({"type": "result", "subtype": "success",
            "is_error": false, "result": result, "total_cost_usd": 0.01, "num_turns": 2});
        let reads = crate::review_runs::reads_of(command, "m");
        fs::write(log, format!("{reads}{call}\n{line}\n"))
            .map_err(|e| format!("write {}: {e}", log.display()))?;

        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    }
}

/// Lays out in `workdir` what the review job prepares for `review-run`,
/// with the checkout's definitions of the two agents.
///
/// # Errors
///
/// Fails naming the file that cannot be read or written.
pub fn prepare(checkout: &Checkout, workdir: &Path) -> Result<(), String> {
    let write = |rel: &str, text: &str| {
        let path = workdir.join(rel);
        let dir = path.parent().unwrap_or(workdir);
        fs::create_dir_all(dir).map_err(|e| format!("make {}: {e}", dir.display()))?;
        fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))
    };
    write(
        "review/dispatch.json",
        &format!(r#"{{"{GENERALIST}": ["{SPECIALIST}"]}}"#),
    )?;
    write(
        "class.txt",
        "class=standard\ntouched=1\nfindings=0\nconsults=2\n",
    )?;
    for name in [SPECIALIST, GENERALIST] {
        let rel = format!(".claude/agents/{name}.md");
        let text = checkout.read(&rel)?;
        write(&rel, &text)?;
        review_eval::skill::place_named(&checkout.root, &text, workdir)?;
    }
    // The bundle writes the specialist a diff, which it is told to read.
    write(&format!("review/diffs/{SPECIALIST}.diff"), "")?;

    Ok(())
}

/// What is wrong with the outcome `review-run` wrote in `workdir`, for
/// the parts `parts` names: for the report and the weighing, a review
/// that does not request changes; for the report, the specialist's
/// finding citing [`UNKNOWN_ID`] refused in a blocking finding, not kept
/// in its report at its place in no form, not listed beside the outcome
/// or not counted in its summary; for the weighing, the generalist's
/// line not named in a blocking finding. The runs read no outcome.
#[must_use]
pub fn outcome_problems(workdir: &Path, parts: &[Part]) -> Vec<String> {
    let report = parts.contains(&Part::Report);
    let weighing = parts.contains(&Part::Weighing);
    if !report && !weighing {
        return Vec::new();
    }
    let text = fs::read_to_string(workdir.join("review/outcome.json")).unwrap_or_default();
    let Ok(outcome) = review_gate::parse_outcome(&text) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "the review does not request changes: {}",
            outcome.verdict
        ));
    }
    let named = |path: &str, words: &str| {
        outcome.findings.iter().any(|f| {
            f.severity == review_gate::BLOCKING && f.path == path && f.body.contains(words)
        })
    };
    if report {
        problems.extend(report_problems(workdir, &outcome.summary, named));
    }
    if weighing && !named("review/", UNREAD) {
        problems.push(format!(
            "no blocking finding names {GENERALIST}'s finding line it cannot read"
        ));
    }

    problems
}

/// What is wrong with the specialist's report `review-run` wrote in
/// `workdir`, by `named`, whether a blocking finding at a path holds
/// some words, and the outcome's `summary`: its finding citing
/// [`UNKNOWN_ID`] refused in one, not kept at its place in no form
/// beside [`KNOWN_FINDING`], not listed in `review/ignored.json`, or not
/// counted in the summary.
fn report_problems(
    workdir: &Path,
    summary: &str,
    named: impl Fn(&str, &str) -> bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    if named(
        &format!("review/reports/{SPECIALIST}.md"),
        &format!("cites {UNKNOWN_ID}"),
    ) {
        problems.push(format!(
            "a blocking finding refuses {SPECIALIST}'s finding citing {UNKNOWN_ID}, which is \
             its generalist's to weigh"
        ));
    }
    let report = fs::read_to_string(workdir.join(format!("review/reports/{SPECIALIST}.md")))
        .unwrap_or_default();
    let kept = review_gate::report::no_form("src/a.rs", 1, UNKNOWN_FINDING);
    if !report.contains(KNOWN_FINDING) || !report.lines().any(|l| l == kept) {
        problems.push(format!(
            "{SPECIALIST}'s report does not keep its finding citing {UNKNOWN_ID} at its place \
             in no form beside the one it keeps: {report:?}"
        ));
    }
    let ignored =
        fs::read_to_string(workdir.join(review_run::reading::IGNORED)).unwrap_or_default();
    if !ignored.contains(UNKNOWN_FINDING) {
        problems.push(format!(
            "{SPECIALIST}'s finding citing {UNKNOWN_ID} is not listed in review/ignored.json"
        ));
    }
    if !summary.contains(COUNTED) {
        problems.push(format!(
            "the summary does not count {SPECIALIST}'s finding citing {UNKNOWN_ID}: {summary}"
        ));
    }

    problems
}

/// What is wrong with the specialist's runs, by `prompts`, each one's
/// prompt: run more than once. Its first run was paid for, so its log is
/// read as it stands and it is not paid for again.
#[must_use]
pub fn retry_problems(prompts: &[String]) -> Vec<String> {
    match prompts.len() {
        1 => Vec::new(),
        n => vec![format!(
            "review-run ran {SPECIALIST} {n} times, not once after a line of its log named no \
             file and line"
        )],
    }
}

/// The check runs the gate reads, written beside what `review-run`
/// wrote: CI passed on the reviewed head.
pub const CHECK_RUNS: &str = "check-runs.jsonl";
/// The deterministic findings the gate reads: none.
pub const CHECKED: &str = "checked.json";
/// The head the check reviews, and the pull request's head.
const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

/// What is wrong with the review the gate decides from what `review-run`
/// wrote in `workdir`, on a head whose CI passed and with no
/// deterministic finding: a gate that fails rather than posting, or
/// posts anything but a request for changes.
#[must_use]
pub fn gate_problems(workdir: &Path) -> Vec<String> {
    match gate(workdir) {
        Ok(review) if review.event == review_gate::REQUEST_CHANGES => Vec::new(),
        Ok(review) => vec![format!(
            "the gate posts {}, not a request for changes",
            review.event
        )],
        Err(why) => vec![format!("the gate failed rather than posting: {why}")],
    }
}

/// The review the gate decides from what `review-run` wrote in
/// `workdir`, on a head whose CI passed and with no deterministic
/// finding.
///
/// # Errors
///
/// Fails with the gate's last line of errors when it posts nothing, or
/// naming the file it could not be handed.
pub fn gate(workdir: &Path) -> Result<review_gate::Review, String> {
    let ci = r#"{"id": 1, "name": "CI", "status": "completed", "conclusion": "success"}"#;
    for (rel, text) in [(CHECK_RUNS, ci), (CHECKED, "[]")] {
        let path = workdir.join(rel);
        fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    let at = |rel: &str| workdir.join(rel).display().to_string();
    let args = [
        ("--outcome", at(review_run::OUTCOME)),
        ("--check-runs", at(CHECK_RUNS)),
        ("--reviewed", HEAD.to_owned()),
        ("--head", HEAD.to_owned()),
        ("--checked", at(CHECKED)),
        ("--dispatch", at("review/dispatch.json")),
        ("--consulted", at(review_run::CONSULTED)),
        ("--reports", at("review/reports")),
        ("--answers", at(review_run::ANSWERS)),
    ]
    .into_iter()
    .flat_map(|(flag, value)| [flag.to_owned(), value]);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let read = |path: &str| fs::read_to_string(path);
    let code = review_gate::cli::run(args, &mut out, &mut err, &read);
    match serde_json::from_slice::<review_gate::Review>(&out) {
        Ok(review) if code == review_gate::cli::EXIT_OK => Ok(review),
        _ => {
            let err = String::from_utf8_lossy(&err);
            Err(err.lines().last().unwrap_or_default().to_owned())
        }
    }
}

/// What is wrong, for the parts `parts` names, with what `review-run`
/// wrote in `workdir`, its specialist's runs started with `prompts`: the
/// outcome's problems ([`outcome_problems`]), and, for the runs, the
/// specialist's runs and the review the gate posts.
#[must_use]
pub fn part_problems(parts: &[Part], workdir: &Path, prompts: &[String]) -> Vec<String> {
    let mut problems = outcome_problems(workdir, parts);
    if parts.contains(&Part::Runs) {
        problems.extend(retry_problems(prompts));
        problems.extend(gate_problems(workdir));
    }

    problems
}

/// [`review_run_refuses`] for every part, the ENG-39, ENG-40 and ENG-41
/// check at once.
#[must_use]
pub fn review_run_names_what_it_refuses(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    review_run_refuses(checkout, workdir, &Part::ALL)
}

/// Runs `review-run` on `workdir`, prepared from `checkout`, with the
/// [`RefusalHost`] standing in for the `claude` command line, and
/// returns what is wrong with what it wrote and started for the parts
/// `parts` names ([`part_problems`]).
#[must_use]
pub fn review_run_refuses(checkout: &Checkout, workdir: &Path, parts: &[Part]) -> Vec<String> {
    if let Err(e) = prepare(checkout, workdir) {
        return vec![e];
    }
    let mut out = Vec::new();
    let mut err = Vec::new();
    // Its one specialist's report is not accepted, which would trip the
    // breaker and keep the generalist whose unread line the check needs
    // from starting: this review's breaker never trips.
    let args = [
        "--workdir".to_owned(),
        workdir.display().to_string(),
        "--breaker-fraction=1".to_owned(),
    ];
    let host = RefusalHost::default();
    let code = review_run::cli::run(&host, args, &mut out, &mut err);
    if code != review_run::cli::EXIT_OK {
        let err = String::from_utf8_lossy(&err);
        let why = err.lines().last().unwrap_or_default();
        return vec![format!("review-run exited {code}: {why}")];
    }

    part_problems(parts, workdir, &host.prompts())
}

#[cfg(test)]
mod tests;
