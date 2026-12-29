//! What a review that a stakeholder's comment brought does with the
//! review outcome an earlier review of the same head kept (ENG-37). The
//! checkout's own `review-verdict.sh` runs beside three stand-ins: a `gh`
//! that lists and downloads the reports of run 7, an `unzip` that lays
//! them out, and a `cargo` that answers as `review-run previous` did in
//! process on the same reports, but only when it is handed the rulings
//! the runner keeps. The script must keep the review outcome with the
//! rulings applied and what `review-run` said of them, and, when they
//! cannot be applied, say so and leave the review to its agents.

use std::fs;
use std::path::Path;

use super::{counted_problems, outcome, settled_problems, text};
use crate::Checkout;
use crate::review_collect::{self, stand_in, write};
use crate::review_evaluation::copy_dir;
use crate::review_resume::HEAD;

/// The script that looks for an earlier review's outcome.
const SCRIPT: &str = "scripts/review-verdict.sh";
/// The review the script stands for, as a problem names it.
const REUSES: &str = "a review that reuses a review outcome";
/// What the script says when the rulings cannot be applied.
const NOT_APPLIED: &str = "The stakeholder's rulings could not be applied";

/// A `gh api` that answers for the reports of run 7, artifact 70: the
/// listing through its `--jq`, and the download with a mark in place of
/// the zip.
const FAKE_GH: &str = r#"#!/bin/sh
case "$2" in
  repos/o/r/actions/runs/7/artifacts\?name=review-reports)
    for filter; do :; done; echo '{"artifacts": [{"id": 70}]}' | jq -r "$filter" ;;
  repos/o/r/actions/artifacts/70/zip) echo "artifact 70" ;;
  *) exit 1 ;;
esac
"#;

/// An `unzip` that lays the kept review out in its last argument, given
/// the download [`FAKE_GH`] marked.
const FAKE_UNZIP: &str = r#"#!/bin/sh
for into; do case "$into" in *.zip) zip=$into ;; esac; done
[ "$(cat "$zip")" = "artifact 70" ] && cp -r kept/. "$into"
"#;

/// A `cargo` that says what `review-run previous verdict` or `previous
/// settle` said, and for the latter writes the review outcome of the
/// directory `SETTLED` names, or fails when it holds none: given the
/// rulings and a directory holding the outcome as raised.
const FAKE_CARGO: &str = r#"#!/bin/sh
while [ $# -gt 1 ]; do
  case "$1" in
    previous) command=$2 ;;
    --dir) dir=$2 ;;
    --rulings) rulings=$2 ;;
  esac
  shift
done
[ "$rulings" = "$RUNNER_TEMP/rulings.json" ] || exit 1
cmp -s kept/raised.json "$dir/raised.json" || exit 1
[ "$command" != settle ] || cp "$SETTLED/outcome.json" "$dir/outcome.json" || exit 1
cat "$command.txt"
"#;

/// What `review-run previous` says given `args`.
fn previous(args: &[&str]) -> Result<String, String> {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    match review_run::previous::run(&args, &mut out, &mut err) {
        review_run::cli::EXIT_OK => Ok(String::from_utf8_lossy(&out).into_owned()),
        _ => Err(String::from_utf8_lossy(&err).trim().to_owned()),
    }
}

/// Lays out in `work` what the script finds after a comment: the
/// stand-ins, run 7 as the one it trusts, what that run's review kept in
/// its review directory `kept`, the same dispatch, and the comments in
/// the file `rulings`.
fn lay_out(work: &Path, kept: &Path, rulings: &str) -> Result<(), String> {
    for dir in ["kept", "settled"] {
        copy_dir(kept, &work.join(dir))?;
    }
    for dir in ["review/reports", "spend"] {
        fs::create_dir_all(work.join(dir)).map_err(|e| format!("make {dir}: {e}"))?;
    }
    let copy = |from: &Path, to: &str| {
        fs::copy(from, work.join(to))
            .map(drop)
            .map_err(|e| format!("copy {}: {e}", from.display()))
    };
    copy(Path::new(rulings), "rulings.json")?;
    copy(&kept.join("dispatch.json"), "review/dispatch.json")?;
    write(work, "spend/trusted-runs.txt", "7\n")?;
    stand_in(work, "gh", FAKE_GH)?;
    stand_in(work, "unzip", FAKE_UNZIP)?;
    stand_in(work, "cargo", FAKE_CARGO)?;

    let at = |rel: &str| work.join(rel).display().to_string();
    let (dir, rulings) = (at("settled"), at("rulings.json"));
    let dispatch = at("review/dispatch.json");
    let weighed = previous(&[
        "verdict",
        "--dir",
        &dir,
        "--head",
        HEAD,
        "--dispatch",
        &dispatch,
        "--rulings",
        &rulings,
    ])?;
    write(work, "verdict.txt", &weighed)?;
    let settled = previous(&["settle", "--dir", &dir, "--rulings", &rulings])?;

    write(work, "settle.txt", &settled)
}

/// Runs the checkout's script in `work` after a comment, `previous
/// settle` writing the review outcome of the directory `settled`; returns
/// what it wrote to the step's outputs and to the job summary.
fn comment(checkout: &Checkout, work: &Path, settled: &str) -> Result<(String, String), String> {
    let at = |rel: &str| work.join(rel).display().to_string();
    let env = [
        ("EVENT", "issue_comment"),
        ("HEAD_SHA", HEAD),
        ("SETTLED", settled),
        ("GITHUB_OUTPUT", &at("outputs.txt")),
        ("GITHUB_STEP_SUMMARY", &at("summary.md")),
    ];
    review_collect::run(checkout, work, SCRIPT, &env)?;

    Ok((text(work, "outputs.txt")?, text(work, "summary.md")?))
}

/// What is wrong with what the checkout's script makes, under `work`, of
/// a review that kept the review directory `kept`, given the comments in
/// the file `rulings`, which settle `settled` findings of it.
///
/// # Errors
///
/// Fails when the script does not run, or `work` cannot be laid out or
/// read.
pub(super) fn reuse_problems(
    checkout: &Checkout,
    work: &Path,
    kept: &Path,
    (rulings, settled): (&str, usize),
) -> Result<Vec<String>, String> {
    let applied = work.join("applied");
    lay_out(&applied, kept, rulings)?;
    let (outputs, summary) = comment(checkout, &applied, "settled")?;
    if outputs != "run=7\nreused=true\n" {
        return Ok(vec![format!(
            "{REUSES} does not apply the stakeholder's rulings to it: {}",
            summary.trim()
        )]);
    }
    let mut problems = settled_problems(REUSES, &outcome(&applied)?);
    let said = text(&applied, "review/run.txt")?;
    problems.extend(counted_problems(REUSES, &said, settled));

    let failed = work.join("failed");
    lay_out(&failed, kept, rulings)?;
    let (outputs, summary) = comment(checkout, &failed, "none")?;
    if outputs != "reused=false\n" || !summary.contains(NOT_APPLIED) {
        problems.push(format!(
            "a review outcome the stakeholder's rulings cannot be applied to is reused all the \
             same, or the job summary does not say why its agents run: {outputs}{summary}"
        ));
    }

    Ok(problems)
}

#[cfg(test)]
mod tests;
