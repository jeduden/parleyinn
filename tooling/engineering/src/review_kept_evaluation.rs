//! ENG-32: a review that reuses an earlier review's outcome (ENG-37)
//! runs the evaluation's cases again unless the earlier review decided
//! them all under an equal reviewer evaluation plan. A stakeholder's
//! `/consent` leaves the head as it is and changes that plan: main's
//! version of a case file it covers judged before it, and the pull
//! request's judges from then on.
//!
//! [`kept_evaluation_problems`] runs the checkout's own two scripts on
//! each evaluation of [`ROWS`]: `review-eval-run-cases.sh` as the earlier
//! review's job, which leaves the plan beside the findings once every case
//! is decided, then `review-eval-read-plan.sh` as the later review's, what
//! the first left standing in for that review's artifact.

use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::Checkout;
use crate::isolation_guard::{drain, wait_within};

/// The script that runs the cases of a plan.
const RUN: &str = "scripts/review-eval-run-cases.sh";
/// The script that keeps an earlier evaluation or has the cases run.
const READ: &str = "scripts/review-eval-read-plan.sh";
/// How long one script may run.
const LIMIT: Duration = Duration::from_secs(60);

/// The commands the scripts call, as functions bash reads before it runs
/// one (`BASH_ENV`): a `cargo` that leaves `FINDINGS`, if any, and ends
/// with `CODE`, a `gh` that prints an artifact's id, and an `unzip` that
/// unpacks the directory `earlier`.
const COMMANDS: &str = r#"
cargo() {
  [ -z "$FINDINGS" ] || echo "$FINDINGS" > review-eval/findings.json
  return "$CODE"
}
gh() { echo 1; }
unzip() {
  for to; do :; done
  cp -R earlier/. "$to"
}
"#;

/// The plan of a pull request that changes a case file, before and after
/// the stakeholder's `/consent` to it, as `review-eval plan` writes them.
const UNCONSENTED: &str =
    r#"[{"component":"lang-rust","reason":"cases changed","unconsented":["a.toml"]}]"#;
const CONSENTED: &str =
    r#"[{"component":"lang-rust","reason":"cases changed","consented":["a.toml"]}]"#;

/// An earlier review's evaluation, and what a later review of the same
/// head must do with it.
struct Row {
    /// Which evaluation it is, as a problem names it.
    what: &'static str,
    /// The earlier review's plan.
    earlier_plan: &'static str,
    /// The exit code the evaluation harness ended with.
    code: &'static str,
    /// The findings the harness left, empty for none.
    findings: &'static str,
    /// Whether every case was decided, so that its script succeeds.
    decided: bool,
    /// The later review's plan.
    later_plan: &'static str,
    /// Whether the later review keeps it.
    kept: bool,
}

/// An evaluation whose cases all passed, found by a review whose plan is
/// equal. Each other row says what sets it apart.
const EQUAL: Row = Row {
    what: "under an equal plan",
    earlier_plan: UNCONSENTED,
    code: "0",
    findings: "[]",
    decided: true,
    later_plan: UNCONSENTED,
    kept: true,
};

/// Every evaluation the check tries.
const ROWS: [Row; 7] = [
    EQUAL,
    Row {
        what: "with a failed case under an equal plan",
        code: "1",
        ..EQUAL
    },
    Row {
        what: "from before a consent that changed the plan",
        later_plan: CONSENTED,
        kept: false,
        ..EQUAL
    },
    Row {
        what: "under a consent that no longer stands",
        earlier_plan: CONSENTED,
        kept: false,
        ..EQUAL
    },
    Row {
        what: "that stopped before its first case",
        code: "1",
        findings: "",
        decided: false,
        kept: false,
        ..EQUAL
    },
    Row {
        what: "whose harness panicked",
        code: "101",
        decided: false,
        kept: false,
        ..EQUAL
    },
    Row {
        what: "whose output held the Claude Code OAuth token",
        code: "3",
        decided: false,
        kept: false,
        ..EQUAL
    },
];

/// What is wrong with which earlier evaluation the scripts of `checkout`
/// keep, each row of [`ROWS`] in a directory of its own under `work`.
///
/// # Errors
///
/// Fails when `work` cannot be written, or a script fails where it must
/// not.
pub fn kept_evaluation_problems(checkout: &Checkout, work: &Path) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    for (i, row) in ROWS.iter().enumerate() {
        let dir = work.join(i.to_string());
        fs::create_dir(&dir).map_err(|e| format!("make {}: {e}", dir.display()))?;
        fs::write(dir.join("commands.sh"), COMMANDS).map_err(|e| format!("write commands: {e}"))?;
        let named = |e| format!("an evaluation {}: {e}", row.what);
        problems.extend(earlier_review(checkout, &dir, row).map_err(named)?);
        problems.extend(later_review(checkout, &dir, row).map_err(named)?);
    }

    Ok(problems)
}

/// Runs the evaluation of `row` in `dir` and leaves its files in
/// `earlier`, as its artifact holds them: the problem when its script
/// succeeds although not every case was decided.
fn earlier_review(checkout: &Checkout, dir: &Path, row: &Row) -> Result<Option<String>, String> {
    let env = [
        ("EVAL_PLAN", row.earlier_plan),
        ("CODE", row.code),
        ("FINDINGS", row.findings),
    ];
    let ended = run(checkout, dir, RUN, &env);
    let problem = (!row.decided && ended.is_ok())
        .then(|| format!("{RUN} succeeds for an evaluation {}", row.what));
    if row.decided {
        ended?;
    }
    fs::rename(dir.join("review-eval"), dir.join("earlier"))
        .map_err(|e| format!("take what {RUN} left: {e}"))?;

    Ok(problem)
}

/// Has the later review of `row` find the evaluation `earlier` in `dir`:
/// the problem when it does not do with it what it must.
fn later_review(checkout: &Checkout, dir: &Path, row: &Row) -> Result<Option<String>, String> {
    run(checkout, dir, READ, &[("EVAL_PLAN", row.later_plan)])?;
    let said = fs::read_to_string(dir.join("outputs")).map_err(|e| format!("read outputs: {e}"))?;
    let does = decision(&said, dir.join("review-eval").exists());
    let must = if row.kept { KEEPS } else { RUNS };

    Ok((does != must).then(|| {
        format!(
            "a review that finds an evaluation {} {does}, want {must}",
            row.what
        )
    }))
}

/// What a review does with an earlier evaluation: it takes it as its own,
/// or runs its plan's cases with no file of it left.
const KEEPS: &str = "keeps it";
const RUNS: &str = "runs its own plan's cases";

/// What a review does with an earlier evaluation, its script having
/// written `said` to the step's outputs and the evaluation's files being
/// `there` or gone.
fn decision(said: &str, there: bool) -> String {
    match (said, there) {
        ("empty=kept\n", true) => KEEPS.to_owned(),
        ("empty=false\n", false) => RUNS.to_owned(),
        ("empty=false\n", true) => format!("{RUNS} over its files"),
        _ => format!("writes {said:?}"),
    }
}

/// Runs `script` of `checkout` in `dir` with [`COMMANDS`], within
/// [`LIMIT`] (ENG-03) and with nothing of this process's environment but
/// the `PATH` (ENG-14).
fn run(checkout: &Checkout, dir: &Path, script: &str, env: &[(&str, &str)]) -> Result<(), String> {
    let mut child = Command::new("bash")
        .arg(checkout.root.join(script))
        .current_dir(dir)
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .env("BASH_ENV", "commands.sh")
        .env("GITHUB_OUTPUT", "outputs")
        .env("REPO", "o/r")
        .env("RUNNER_TEMP", ".")
        .env("VERDICT_RUN", "1")
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("start {script}: {e}"))?;
    let status = wait_within(&mut child, LIMIT).map_err(|e| format!("{script}: {e}"))?;
    if status.success() {
        return Ok(());
    }
    let mut said = child.stdout.take().map(drain).unwrap_or_default();
    said.push_str(&child.stderr.take().map(drain).unwrap_or_default());

    Err(format!("{script} failed: {}", said.trim()))
}

#[cfg(test)]
mod tests;
