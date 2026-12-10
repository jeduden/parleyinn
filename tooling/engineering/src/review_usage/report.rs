//! What `review-run usage` writes, run on the logs of a review built
//! here (ENG-46): the data and the page, the comparison with the
//! previous review's report, and how the command fails open.

use std::fs;
use std::path::Path;

use review_run::controls::PULL_REQUEST_COST_USD;
use review_run::usage_report::{self, Report};

use super::{PREVIOUS_SCRIPT, previous_problems};
use crate::Checkout;

/// A result line: `cost` over `model`, with token counts by class.
fn result(model: &str, cost: f64, output: u64, cache_read: u64) -> String {
    format!(
        "{{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"ok\",\"total_cost_usd\":{cost},\
         \"num_turns\":2,\"duration_ms\":2000,\"modelUsage\":{{\"{model}\":{{\"inputTokens\":10,\
         \"outputTokens\":{output},\"cacheReadInputTokens\":{cache_read},\
         \"cacheCreationInputTokens\":40,\"cacheCreationEphemeral5mInputTokens\":10,\
         \"cacheCreationEphemeral1hInputTokens\":30,\"costUSD\":{cost}}}}}}}\n"
    )
}

/// The generalist's first line: a call of the model that reads the bundle.
const READ_BUNDLE: &str = "{\"type\":\"assistant\",\"message\":{\"id\":\"m\",\"model\":\"claude-sonnet-5-5\",\"usage\":{\"output_tokens\":1},\"content\":[{\"type\":\"tool_use\",\"id\":\"r\",\"name\":\"Read\",\"input\":{\"file_path\":\"review/bundle.md\"}}]}}\n";

/// The files of a review in `dir`: a specialist's, a second specialist's
/// and a generalist's run logs, each with the result's model usage, the
/// two specialists' context files quoting one id, and a bundle.
fn write_review(dir: &Path) -> Result<(), String> {
    let files = [
        (
            "review/logs/lang-rust.jsonl",
            result("claude-haiku-5-5", 0.2, 100, 1000),
        ),
        (
            "review/logs/lang-toml.jsonl",
            result("claude-haiku-5-5", 0.1, 50, 500),
        ),
        (
            "review/logs/review-code.jsonl",
            format!(
                "{READ_BUNDLE}{}",
                result("claude-sonnet-5-5", 1.0, 400, 5000)
            ),
        ),
        ("review/context/lang-rust.md", "PIN-02 a\n".to_owned()),
        ("review/context/lang-toml.md", "PIN-02 a\n".to_owned()),
        ("review/bundle.md", "0123456789".to_owned()),
    ];
    for (rel, text) in files {
        let path = dir.join(rel);
        let parent = path.parent().unwrap_or(dir);
        fs::create_dir_all(parent).map_err(|e| format!("make {}: {e}", parent.display()))?;
        fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    }

    Ok(())
}

/// Runs `review-run usage` over the review in `workdir`, writing under
/// `out`, with `extra` arguments; what it printed to stderr and its
/// exit code.
fn run_usage(workdir: &Path, out: &Path, extra: &[&str]) -> (u8, String) {
    let mut args: Vec<String> = [
        "--workdir",
        &workdir.to_string_lossy(),
        "--out",
        &out.to_string_lossy(),
    ]
    .map(str::to_owned)
    .into();
    args.extend(extra.iter().map(|a| (*a).to_owned()));
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = usage_report::run(&args, &mut stdout, &mut stderr);

    (code, String::from_utf8_lossy(&stderr).into_owned())
}

/// What is wrong with `review-run usage` run on the logs of a review
/// written in `workdir`: it must write `usage.json`, the data, and
/// `report.html`, a page with no script, link or address, holding each
/// run's agent, tier and tokens by class and its cost from its result,
/// the review's cost by tier and the cost cap; and the requirement ids
/// its context files repeat and the bundle.
#[must_use]
pub fn report_problems(workdir: &Path) -> Vec<String> {
    let out = workdir.join("usage");
    let ran = write_review(workdir)
        .and_then(|()| written(workdir, &out, &["--spent-before", "0.5"]))
        .and_then(|()| outputs(&out));
    match ran {
        Ok((report, page)) => {
            let mut problems = data_problems(&report);
            problems.extend(page_problems(&page));
            problems
        }
        Err(e) => vec![e],
    }
}

/// The data and the page `review-run usage` wrote under `out`.
fn outputs(out: &Path) -> Result<(Report, String), String> {
    let data = fs::read_to_string(out.join(usage_report::DATA))
        .map_err(|e| format!("review-run usage wrote no usage.json: {e}"))?;
    let report =
        serde_json::from_str(&data).map_err(|e| format!("usage.json does not read: {e}"))?;
    let page = fs::read_to_string(out.join(usage_report::PAGE))
        .map_err(|e| format!("review-run usage wrote no report.html: {e}"))?;

    Ok((report, page))
}

/// `review-run usage` run over `workdir` with `extra` arguments, as it
/// must end: with 0.
fn written(workdir: &Path, out: &Path, extra: &[&str]) -> Result<(), String> {
    match run_usage(workdir, out, extra) {
        (0, _) => Ok(()),
        (code, err) => Err(format!("review-run usage exited {code}: {err}")),
    }
}

/// What is wrong with the report's data: each run with its tier, tokens
/// by class and the cost its result reported, the review's cost by tier,
/// the cap used, and what its context files repeat and its bundle.
fn data_problems(report: &Report) -> Vec<String> {
    let mut problems = Vec::new();
    let mut run = |agent: &str, tier: &str, cost: f64, output: u64| match report
        .runs
        .iter()
        .find(|r| r.agent == agent)
    {
        Some(r) if r.tier == tier && (r.cost_usd - cost).abs() < 1e-9 => {
            let tokens = r.models.first().map(|m| {
                (
                    m.input_tokens,
                    m.output_tokens,
                    m.cache_creation_ephemeral_5m_input_tokens,
                    m.cache_creation_ephemeral_1h_input_tokens,
                )
            });
            if tokens.is_none_or(|t| t.0 != 10 || t.1 != output || t.2 != 10 || t.3 != 30) {
                problems.push(format!(
                    "usage.json gives {agent} the tokens {tokens:?} by class, not the result's"
                ));
            }
        }
        other => problems.push(format!(
            "usage.json gives {agent} as {other:?}, not a {tier} run costing {cost} USD"
        )),
    };
    run("lang-rust", "specialist", 0.2, 100);
    run("lang-toml", "specialist", 0.1, 50);
    run("review-code", "generalist", 1.0, 400);
    if (report.total_cost_usd - 1.3).abs() > 1e-9 {
        problems.push(format!(
            "usage.json sums the runs to {} USD, not the 1.3 their results gave",
            report.total_cost_usd
        ));
    }
    let tiers: Vec<(&str, usize)> = report
        .tiers
        .iter()
        .map(|t| (t.tier.as_str(), t.runs))
        .collect();
    if tiers != [("specialist", 2), ("generalist", 1)]
        && tiers != [("generalist", 1), ("specialist", 2)]
    {
        problems.push(format!(
            "usage.json gives the cost by tier {tiers:?}, not 2 specialists and 1 generalist"
        ));
    }
    if report.tokens.output != 550 || report.class_cost.output <= 0.0 {
        problems.push("usage.json does not give the review's tokens and cost by class".to_owned());
    }
    if (report.cap_usd - PULL_REQUEST_COST_USD).abs() > 1e-9
        || (report.spent_before_usd - 0.5).abs() > 1e-9
    {
        problems.push(format!(
            "usage.json gives the cost cap as {} USD with {} spent before, not {PULL_REQUEST_COST_USD} and 0.5",
            report.cap_usd, report.spent_before_usd
        ));
    }
    if report
        .duplication
        .top
        .first()
        .is_none_or(|r| r.id != "PIN-02" || r.files != 2)
    {
        problems.push("usage.json does not name the id both context files quote".to_owned());
    }
    problems.extend(field_problems(report));
    if report.duplication.bundle_bytes != 10 {
        problems.push("usage.json does not give the bundle's bytes".to_owned());
    }

    problems
}

/// What is wrong with the fields of each run the requirement names past
/// its tokens and cost: the part, the model, the turns, the duration, the
/// outcome, the bytes it was handed and the files it read. The review
/// `write_review` makes has no part, two turns of two seconds each, a
/// success, a context file of 9 bytes for each specialist and a bundle of
/// 10 bytes for the generalist, who read the bundle once.
fn field_problems(report: &Report) -> Vec<String> {
    let mut problems = Vec::new();
    for (agent, model, context, bundle) in [
        ("lang-rust", "claude-haiku-5-5", 9, 0),
        ("lang-toml", "claude-haiku-5-5", 9, 0),
        ("review-code", "claude-sonnet-5-5", 0, 10),
    ] {
        let Some(r) = report.runs.iter().find(|r| r.agent == agent) else {
            continue;
        };
        let files: Vec<(&str, &str, u64, u64)> = r
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.tool.as_str(), f.count, f.bytes))
            .collect();
        let read = if bundle > 0 {
            vec![("review/bundle.md", "read", 1, 10)]
        } else {
            Vec::new()
        };
        for (field, right) in [
            ("part", r.part.is_none()),
            ("model", r.model == model),
            ("turns", r.turns == 2),
            ("duration", r.duration_ms == 2000),
            ("outcome", r.outcome == "success"),
            (
                "bytes it was handed",
                (r.handed.context_bytes, r.handed.bundle_bytes) == (context, bundle),
            ),
            ("files it read", files == read),
        ] {
            if !right {
                problems.push(format!(
                    "usage.json gives {agent} no right {field}, as its log and the files show"
                ));
            }
        }
    }

    problems
}

/// What is wrong with the report's page: one file, its style and charts
/// inline, no script, link or address, and each run's agent on it.
fn page_problems(page: &str) -> Vec<String> {
    let mut problems = Vec::new();
    // An SVG's namespace is a name, not an address the page fetches.
    let page = page.replace("xmlns=\"http://www.w3.org/2000/svg\"", "");
    for banned in [
        "<script", "<link", "http://", "https://", " src=", "href=", "@import", "url(",
    ] {
        if page.contains(banned) {
            problems.push(format!(
                "report.html is not self-contained: it holds {banned:?}"
            ));
        }
    }
    for needed in [
        "<style",
        "<svg",
        "lang-rust",
        "lang-toml",
        "review-code",
        "PIN-02",
    ] {
        if !page.contains(needed) {
            problems.push(format!("report.html does not hold {needed:?}"));
        }
    }

    problems
}

/// What is wrong with the comparison, over a review written in
/// `workdir`: given the report's own data as the previous review's, the
/// page compares the two reviews.
#[must_use]
pub fn compare_problems(workdir: &Path) -> Vec<String> {
    let out = workdir.join("usage");
    let again = workdir.join("again");
    let previous = out.join(usage_report::DATA).to_string_lossy().into_owned();
    let ran = write_review(workdir)
        .and_then(|()| written(workdir, &out, &[]))
        .and_then(|()| written(workdir, &again, &["--previous", &previous]))
        .and_then(|()| {
            fs::read_to_string(again.join(usage_report::PAGE))
                .map_err(|e| format!("review-run usage wrote no report.html: {e}"))
        });
    match ran {
        Ok(page) => comparison_problems(&page),
        Err(e) => vec![e],
    }
}

/// What is wrong with a `page` written given a previous report: it must
/// compare the two reviews.
fn comparison_problems(page: &str) -> Vec<String> {
    if page.contains("Against the previous review") {
        return Vec::new();
    }

    vec!["report.html given the previous review's report compares no reviews".to_owned()]
}

/// What is wrong with how the report fails open, over a review written
/// in `workdir`: the script that fetches the previous report must pick
/// by main's review workflow's artifacts and never fail; a previous
/// report that does not read and a log that does not read must be a
/// note on stderr with both files written; and a report that cannot be
/// written must end `review-run usage` in a failure the step turns into
/// a warning.
///
/// # Errors
///
/// Fails when the script cannot be read.
pub fn fail_open_problems(checkout: &Checkout, workdir: &Path) -> Result<Vec<String>, String> {
    let mut problems = previous_problems(&checkout.read(PREVIOUS_SCRIPT)?);
    match unreadable_inputs(workdir) {
        Ok(broken) => {
            problems.extend(noted(
                workdir,
                "a previous report that does not read",
                &["--previous", &broken],
                "no comparison",
            ));
            problems.extend(noted(
                workdir,
                "a previous report that could not be fetched",
                &["--previous-missing", "api.github.com did not answer"],
                "previous report not fetched: api.github.com did not answer",
            ));
            problems.extend(noted(
                workdir,
                "a log that does not read",
                &[],
                "read lang-bad.jsonl",
            ));
            // An output path under a file cannot be made.
            problems.extend(fails_to_write(
                workdir,
                &workdir.join("review/bundle.md/out"),
            ));
        }
        Err(e) => problems.push(e),
    }

    Ok(problems)
}

/// Writes the review of `workdir`, a previous report that does not read
/// and a log that does not read, a directory by the name of one; the
/// previous report's path.
fn unreadable_inputs(workdir: &Path) -> Result<String, String> {
    write_review(workdir)?;
    let broken = workdir.join("broken.json");
    fs::write(&broken, "{").map_err(|e| format!("write {}: {e}", broken.display()))?;
    let log = workdir.join("review/logs/lang-bad.jsonl");
    fs::create_dir_all(&log).map_err(|e| format!("make {}: {e}", log.display()))?;

    Ok(broken.to_string_lossy().into_owned())
}

/// What is wrong with `review-run usage` given `what`, the arguments
/// `args`: it must exit 0 with `note` on stderr and both files written.
fn noted(workdir: &Path, what: &str, args: &[&str], note: &str) -> Option<String> {
    let out = workdir.join(what.replace(' ', "-"));
    let (code, err) = run_usage(workdir, &out, args);
    let both = [usage_report::DATA, usage_report::PAGE]
        .iter()
        .all(|file| out.join(file).is_file());
    // The note is on the page as well as stderr, so a reader of the page
    // sees what the report could not read (ENG-46).
    let on_page =
        fs::read_to_string(out.join(usage_report::PAGE)).is_ok_and(|page| page.contains(note));

    (code != 0 || !both || !err.contains(note) || !on_page).then(|| {
        format!("review-run usage given {what} exited {code}: {err}, not a note beside both files")
    })
}

/// What is wrong with how `review-run usage` scrubs what it prints and
/// writes of the Claude token, over a review written in `workdir`
/// (ENG-28, I6).
#[must_use]
pub fn scrubbed_problems(workdir: &Path) -> Vec<String> {
    match write_review(workdir) {
        Ok(()) => scrub_problems(workdir).into_iter().collect(),
        Err(e) => vec![e],
    }
}

/// A token-shaped secret staged for the check, and the path an agent
/// chose that holds it.
const TOKEN: &str = "sk-ant-oat01-check0123456789abcdefghijklmnopqrstuvwxyz";

/// What is wrong with how `review-run usage` scrubs, given the staged credential, a log whose agent read a path
/// holding the token must leave no form of it on stderr, in `usage.json`
/// or on `report.html`, and the run must end in 3 (ENG-28, I6).
fn scrub_problems(workdir: &Path) -> Option<String> {
    let cred = workdir.join("credential");
    let out = workdir.join("scrubbed");
    let call = format!(
        "{{\"type\":\"assistant\",\"message\":{{\"id\":\"m\",\"model\":\"m\",\"usage\":{{\"output_tokens\":1}},\"content\":[{{\"type\":\"tool_use\",\"id\":\"r\",\"name\":\"Read\",\"input\":{{\"file_path\":\"review/bundle.md/{TOKEN}\"}}}}]}}}}\n"
    );
    let staged = fs::create_dir_all(&cred)
        .and_then(|()| {
            fs::write(
                cred.join(".credentials.json"),
                format!("{{\"claudeAiOauth\":{{\"accessToken\":\"{TOKEN}\"}}}}"),
            )
        })
        .and_then(|()| fs::write(workdir.join("review/logs/lang-leak.jsonl"), call));
    if let Err(e) = staged {
        return Some(format!("stage the credential for the scrub check: {e}"));
    }
    let (code, err) = run_usage(workdir, &out, &["--credential", &cred.to_string_lossy()]);
    let held = [usage_report::DATA, usage_report::PAGE]
        .iter()
        .any(|file| fs::read_to_string(out.join(file)).map_or(true, |t| t.contains(TOKEN)));

    (code != usage_report::EXIT_LEAK || err.contains(TOKEN) || held).then(|| {
        format!(
            "review-run usage given the credential exited {code} and printed or wrote the Claude token unscrubbed: {err}"
        )
    })
}

/// What is wrong with `review-run usage` writing to `out`, a path that
/// cannot be written: it must fail, so the step raises its warning.
fn fails_to_write(workdir: &Path, out: &Path) -> Option<String> {
    (run_usage(workdir, out, &[]).0 == 0).then(|| {
        "review-run usage that wrote no report ended in 0, so no warning is raised".to_owned()
    })
}

#[cfg(test)]
mod tests;
