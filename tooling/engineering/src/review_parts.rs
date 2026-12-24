//! ENG-39: a specialist whose diff is past `review-run`'s split limit
//! runs in parts. The check runs `review-run` on a work directory whose
//! one specialist has a diff of three files no two of which fit one
//! part, with a stand-in for the `claude` command line that states, in
//! each part's run, a finding every part states and one of its own
//! part's. Run whole, the specialist must run once per part, each told
//! its own part's diff file, and its report must be the merge of its
//! parts'; run with one part cut off at its turn budget after it read
//! its whole part, that part's log must be read as it stands: the
//! specialist consulted, named nowhere as not reviewed, and every part's
//! findings kept; run with one part that ends before any model call,
//! the review must request changes naming that part, its gap must name
//! it, and the gate must post nothing, the specialist not consulted.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use review_eval::host::{Command, Host, Output};
use review_run::parts::LIMIT;

use crate::Checkout;
use crate::review_runs::{FINDING, agent_of};

/// The specialist the check splits.
pub const SPECIALIST: &str = "test-engineer-unit";
/// The generalist that weighs it.
pub const GENERALIST: &str = "review-code";
/// The files of its diff, in path order, one part each.
pub const FILES: [&str; 3] = ["src/x1.rs", "src/x2.rs", "src/x3.rs"];

/// The finding a part's run states on its own part, `i` from one.
#[must_use]
pub fn own_finding(i: usize) -> String {
    format!("src/part{i}.rs:1 — if not addressed: part {i} breaks — I9")
}

/// The part of its diff a run's `prompt` tells it it has, from one.
#[must_use]
pub fn part_of(prompt: &str) -> Option<usize> {
    let rest = prompt.split("you are part ").nth(1)?;
    rest.split(' ').next()?.parse().ok()
}

/// A stand-in for the `claude` command line: each part of the
/// specialist reads its whole part, states [`FINDING`] and its own
/// part's, then its outcome line, except part `cut`, whose run ends at
/// its turn budget after its findings, and part `silent`, whose run
/// ends before any model call; the generalist keeps the finding as a
/// nit. Every specialist prompt is kept.
#[derive(Debug, Default)]
pub struct PartHost {
    pub cut: Option<usize>,
    pub silent: Option<usize>,
    pub prompts: Mutex<Vec<String>>,
}

/// The log of a run that ended before any model call, costing nothing.
const SILENT: &str = "{\"type\":\"result\",\"subtype\":\"error_during_execution\",\
                      \"is_error\":true,\"result\":\"\",\"total_cost_usd\":0,\"num_turns\":1}\n";

impl Host for PartHost {
    fn run(&self, command: &Command) -> Result<Output, String> {
        if let Some(out) = crate::review_runs::version(command) {
            return Ok(out);
        }
        let agent = agent_of(command);
        let prompt = command.args.get(1).cloned().unwrap_or_default();
        let (text, subtype, result) = if agent == GENERALIST {
            let answer = format!(
                "src/a.rs:1 — nit — a long line — {SPECIALIST}\n{agent} finds its scope sound."
            );
            (answer.clone(), "success", answer)
        } else {
            let part = part_of(&prompt).unwrap_or_default();
            if let Ok(mut prompts) = self.prompts.lock() {
                prompts.push(prompt);
            }
            if self.silent == Some(part) {
                let log = command
                    .stdout_to
                    .as_deref()
                    .ok_or("the run logs to no file")?;
                fs::write(log, SILENT).map_err(|e| format!("write {}: {e}", log.display()))?;
                return Ok(Output {
                    code: Some(0),
                    ..Output::default()
                });
            }
            let text = format!("{FINDING}\n{}", own_finding(part));
            if self.cut == Some(part) {
                (text, "error_max_turns", String::new())
            } else {
                (text, "success", format!("outcome: findings — part {part}."))
            }
        };
        let log = command
            .stdout_to
            .as_deref()
            .ok_or("the run logs to no file")?;
        let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null, "message": {
            "id": "m", "model": "claude-haiku-5-5", "usage": {},
            "content": [{"type": "text", "text": text}]}});
        let line = serde_json::json!({"type": "result", "subtype": subtype,
            "is_error": subtype != "success", "result": result, "total_cost_usd": 0.01,
            "num_turns": 2});
        let reads = crate::review_runs::reads_of(command, "m");
        fs::write(log, format!("{reads}{call}\n{line}\n"))
            .map_err(|e| format!("write {}: {e}", log.display()))?;

        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    }
}

/// The specialist's diff: each of [`FILES`] just over half of
/// [`LIMIT`], so no two fit one part.
#[must_use]
pub fn big_diff() -> String {
    let line = format!("+{}\n", "x".repeat(99));
    FILES
        .iter()
        .map(|path| {
            let head = format!("diff --git a/{path} b/{path}\n");
            let lines = (LIMIT / 2 + 1).div_ceil(line.len());
            format!("{head}{}", line.repeat(lines))
        })
        .collect()
}

/// Lays out in `workdir` what the review job prepares for `review-run`,
/// with the checkout's definitions of the two agents and the
/// specialist's diff past the limit.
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
    write(&format!("review/diffs/{SPECIALIST}.diff"), &big_diff())?;
    for name in [SPECIALIST, GENERALIST] {
        let rel = format!(".claude/agents/{name}.md");
        let text = checkout.read(&rel)?;
        write(&rel, &text)?;
        review_eval::skill::place_named(&checkout.root, &text, workdir)?;
    }

    Ok(())
}

/// Runs `review-run` on `workdir`, prepared from `checkout`, its
/// specialist's runs as `host` answers them: the prompts they got, or
/// why it could not run.
///
/// # Errors
///
/// Fails when the work directory cannot be prepared or review-run
/// exits with a failure.
pub fn run(checkout: &Checkout, workdir: &Path, host: PartHost) -> Result<Vec<String>, String> {
    prepare(checkout, workdir)?;
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = ["--workdir".to_owned(), workdir.display().to_string()];
    let code = review_run::cli::run(&host, args, &mut out, &mut err);
    if code != review_run::cli::EXIT_OK {
        let err = String::from_utf8_lossy(&err);
        let why = err.lines().last().unwrap_or_default();
        return Err(format!("review-run exited {code}: {why}"));
    }

    Ok(host.prompts.into_inner().unwrap_or_default())
}

/// What is wrong with a whole run's `prompts` and what it wrote in
/// `workdir`: a part count other than one per file, a part not told its
/// own diff file, a report that is not its parts' merged, and a
/// specialist that answered in every part but is not consulted.
#[must_use]
pub fn whole_problems(prompts: &[String], workdir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    if prompts.len() != FILES.len() {
        problems.push(format!(
            "{SPECIALIST} ran {} times, not once per part of its diff",
            prompts.len()
        ));
    }
    for i in 1..=FILES.len() {
        let file = format!("`review/diffs/{SPECIALIST}.{i}.diff`");
        if !prompts
            .iter()
            .any(|p| part_of(p) == Some(i) && p.contains(&file))
        {
            problems.push(format!("no run of {SPECIALIST} was told part {i}, {file}"));
        }
    }
    let read = |rel: &str| fs::read_to_string(workdir.join(rel)).unwrap_or_default();
    let report = read(&format!("review/reports/{SPECIALIST}.md"));
    let mut want: Vec<String> = vec![FINDING.to_owned()];
    want.extend((1..=FILES.len()).map(own_finding));
    let outcome = (1..=FILES.len())
        .map(|i| format!("part {i}, findings — part {i}."))
        .collect::<Vec<_>>()
        .join("; ");
    want.push(format!(
        "outcome: findings — in {} parts: {outcome}",
        FILES.len()
    ));
    if report != format!("{}\n", want.join("\n")) {
        problems.push(format!(
            "{SPECIALIST}'s report is not the merge of its parts' reports: {report:?}"
        ));
    }
    if !read("review/consulted.json").contains(&format!("\"{SPECIALIST}\"")) {
        problems.push(format!(
            "{SPECIALIST} answered in every part but is not consulted"
        ));
    }

    problems
}

/// What is wrong with what a run whose part 2 was cut off, after it
/// read its whole part and stated its findings, wrote in `workdir`: the
/// specialist not consulted or named not reviewed, and a report that is
/// not every part's findings ended with the outcome merged from theirs,
/// part 2's given by its lines.
#[must_use]
pub fn cut_problems(workdir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let read = |rel: &str| fs::read_to_string(workdir.join(rel)).unwrap_or_default();
    if !read("review/consulted.json").contains(&format!("\"{SPECIALIST}\"")) {
        problems.push(format!(
            "{SPECIALIST}, whose part 2 was cut off after it read its whole part, is not consulted"
        ));
    }
    let gaps = review_run::gaps::parse(&read(review_run::gaps::GAPS)).unwrap_or_default();
    if let Some(gap) = gaps.iter().find(|g| g.name == SPECIALIST) {
        problems.push(format!(
            "{SPECIALIST}, which read every part whole, is named not reviewed: {}",
            gap.reason
        ));
    }
    let report = read(&format!("review/reports/{SPECIALIST}.md"));
    let mut want: Vec<String> = vec![FINDING.to_owned()];
    want.extend((1..=FILES.len()).map(own_finding));
    want.push(format!(
        "outcome: findings — in {} parts: part 1, findings — part 1.; part 2, findings — 2 \
         findings stated in the run log; part 3, findings — part 3.",
        FILES.len()
    ));
    if report != format!("{}\n", want.join("\n")) {
        problems.push(format!(
            "{SPECIALIST}'s report does not keep every part's findings, part 2's read as it \
             stands: {report:?}"
        ));
    }

    problems
}

/// Whether `error`, the gate's, names `agent` among the agents
/// dispatched but not consulted, alone or with why it did not run.
fn left_out(error: &str, agent: &str) -> bool {
    let with_why = format!("{agent} (");
    error
        .split_once("dispatched but not consulted: ")
        .is_some_and(|(_, names)| {
            (names.split(", ")).any(|n| n == agent || n.starts_with(&with_why))
        })
}

/// What is wrong with what a run whose part 2 ended before any model
/// call, and again when run once more, wrote in `workdir`: a review that
/// does not request changes naming that part in a blocking finding, a
/// gap that does not name it, and a gate that posts a review the
/// specialist did not run in.
#[must_use]
pub fn silent_problems(workdir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let read = |rel: &str| fs::read_to_string(workdir.join(rel)).unwrap_or_default();
    let named = format!("{SPECIALIST} did not run (part 2 of {}: ", FILES.len());
    let blocks = review_gate::parse_outcome(&read(review_run::OUTCOME)).is_ok_and(|o| {
        o.verdict == review_gate::REQUEST_CHANGES_VERDICT
            && o.findings
                .iter()
                .any(|f| f.severity == review_gate::BLOCKING && f.body.starts_with(&named))
    });
    if !blocks {
        problems.push(format!(
            "a part of {SPECIALIST} that did not run does not fail the review naming it"
        ));
    }
    let gaps = review_run::gaps::parse(&read(review_run::gaps::GAPS)).unwrap_or_default();
    if !gaps
        .iter()
        .any(|g| g.name == SPECIALIST && g.part == Some(2) && g.reason.starts_with("silent:"))
    {
        problems.push(format!(
            "the part of {SPECIALIST} that did not run is not its gap: {gaps:?}"
        ));
    }
    let refused = crate::review_refusals::gate(workdir).is_err_and(|e| left_out(&e, SPECIALIST));
    if !refused {
        problems.push(format!(
            "the gate posts a review a part of {SPECIALIST} did not run in"
        ));
    }

    problems
}

/// Runs `review-run` on three work directories under `workdir`, from
/// `checkout`: one whole, one with the specialist's part 2 cut off, one
/// with its part 2 ending before any model call, and returns what is
/// wrong with what each ran and wrote.
#[must_use]
pub fn review_runs_in_parts(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    let (whole, cut, silent) = (
        workdir.join("whole"),
        workdir.join("cut"),
        workdir.join("silent"),
    );
    let mut problems = match run(checkout, &whole, PartHost::default()) {
        Ok(prompts) => whole_problems(&prompts, &whole),
        Err(e) => vec![e],
    };
    let host = |cut, silent| PartHost {
        cut,
        silent,
        ..PartHost::default()
    };
    match run(checkout, &cut, host(Some(2), None)) {
        Ok(_) => problems.extend(cut_problems(&cut)),
        Err(e) => problems.push(e),
    }
    match run(checkout, &silent, host(None, Some(2))) {
        Ok(_) => problems.extend(silent_problems(&silent)),
        Err(e) => problems.push(e),
    }

    problems
}

#[cfg(test)]
mod tests;
