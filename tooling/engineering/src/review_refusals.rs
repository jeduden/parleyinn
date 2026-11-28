//! ENG-28: what the review's runner names instead of passing by. The
//! gate holds no tree, so it reads a cited id by its shape alone; the
//! runner, which reads the SRS, names a specialist's finding that cites
//! an id no requirement or invariant has in a blocking finding, quoting
//! it, and keeps it out of the report its generalist reads. A
//! generalist's finding line the runner cannot read is named the same
//! way, never dropped as prose. The run was paid for, so its specialist
//! is not run again (ENG-39). The check runs `review-run` on a work
//! directory with a stand-in for the `claude` command line whose
//! specialist cites such an id on every run and whose generalist answers
//! such a line, and requires the specialist run once, a review that
//! requests changes naming both, and the gate, run on what `review-run`
//! wrote, posting that request rather than failing (ENG-39).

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
/// A finding the specialist states beside the one citing [`UNKNOWN_ID`],
/// citing an invariant, which stays in its report.
pub const KNOWN_FINDING: &str = "src/b.rs:2 — if not addressed: a panic stops the hook — I9";
/// The finding line the generalist answers, its place unreadable.
pub const UNREAD: &str = "src/a.rs:x — blocking — an unwrap — lang-rust";

/// A stand-in for the `claude` command line: the specialist states a
/// finding citing [`UNKNOWN_ID`] and answers its outcome line on every
/// run, each run's prompt kept; the generalist answers [`UNREAD`] and a
/// closing sentence.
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
                format!(
                    "src/a.rs:1 — if not addressed: a hook panics — {UNKNOWN_ID}\n{KNOWN_FINDING}"
                ),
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
        write(&rel, &checkout.read(&rel)?)?;
    }
    // The bundle writes the specialist a diff, which it is told to read.
    write(&format!("review/diffs/{SPECIALIST}.diff"), "")?;

    Ok(())
}

/// What is wrong with the outcome `review-run` wrote in `workdir`: a
/// review that does not request changes, and each of the two not named
/// in a blocking finding.
#[must_use]
pub fn outcome_problems(workdir: &Path) -> Vec<String> {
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
    if !named(
        &format!("review/reports/{SPECIALIST}.md"),
        &format!("cites {UNKNOWN_ID}"),
    ) {
        problems.push(format!(
            "no blocking finding names {SPECIALIST}'s report citing {UNKNOWN_ID}"
        ));
    }
    if !named("review/", UNREAD) {
        problems.push(format!(
            "no blocking finding names {GENERALIST}'s finding line it cannot read"
        ));
    }
    let report = fs::read_to_string(workdir.join(format!("review/reports/{SPECIALIST}.md")))
        .unwrap_or_default();
    if !report.contains(KNOWN_FINDING) || report.contains(UNKNOWN_ID) {
        problems.push(format!(
            "{SPECIALIST}'s report does not keep its finding apart from the one citing \
             {UNKNOWN_ID}: {report:?}"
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
            "review-run ran {SPECIALIST} {n} times, not once after it cited an unknown id"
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

/// Runs `review-run` on `workdir`, prepared from `checkout`, with the
/// [`RefusalHost`] standing in for the `claude` command line, and
/// returns what is wrong with the review it decided, the runs it
/// started and the review the gate posts from it.
#[must_use]
pub fn review_run_names_what_it_refuses(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    if let Err(e) = prepare(checkout, workdir) {
        return vec![e];
    }
    let mut out = Vec::new();
    let mut err = Vec::new();
    // Its one specialist is refused, which would trip the breaker and
    // keep the generalist whose unread line the check needs from
    // starting: this review's breaker never trips.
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

    let mut problems = outcome_problems(workdir);
    problems.extend(retry_problems(&host.prompts()));
    problems.extend(gate_problems(workdir));

    problems
}

#[cfg(test)]
mod tests;
