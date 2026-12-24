//! `review-run` on the work directory of a pull request reviewed twice,
//! with a stand-in for the `claude` command line (ENG-47): the first
//! review keeps its round, the next reads only what changed since. The
//! runs are observed; what each observation must be is judged by the
//! functions beside them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use review_gate::ReviewOutcome;
use review_run::findings::Tracked;
use review_run::interdiff::{CARRIED, ROUND, Round};

use super::blocking;
use crate::Checkout;
use crate::review_controls::ControlHost;
use crate::review_rulings::{outcome, rule_on};
use crate::review_runs::{self, agent_of};

/// The head the first review read and the head of the next.
const FIRST: &str = "1111111111111111111111111111111111111111";
const NEXT: &str = "2222222222222222222222222222222222222222";
/// Each specialist's files, in its own diff.
const FILES: [(&str, &[&str]); 3] = [
    ("lang-rust", &["src/a.rs", "src/b.rs"]),
    ("test-engineer-unit", &["tests/a.rs"]),
    ("lang-markdown", &["docs/a.md"]),
];
/// The file changed after the first review.
const CHANGED: &str = "src/a.rs";
/// The file the previous review held a blocking finding on that was not
/// changed.
const KEPT: &str = "docs/a.md";
/// The file the pull request drops after the first review, with a blocking
/// finding open on it.
const DROPPED: &str = "tests/a.rs";
/// The file the previous review held a blocking finding on that was not
/// changed and that a stakeholder ruling settled since.
const SETTLED: &str = "src/b.rs";
/// Where a review keeps the files its agents read: their diffs, their
/// review contexts and the generalists' weighing packs.
const GIVEN: [&str; 3] = ["review/diffs", "review/context", "review/packs"];
/// How many agents the work directory dispatches, and how many an
/// interdiff round of [`CHANGED`] runs.
const ALL: usize = 5;
const SOME: usize = 2;

/// Writes `text` to `path`, its directory made.
fn put(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or(path);
    fs::create_dir_all(dir)
        .and_then(|()| fs::write(path, text))
        .map_err(|e| format!("write {}: {e}", path.display()))
}

/// The text of the file at `path`, which the review has written.
///
/// # Errors
///
/// Fails naming the file when it cannot be read: a round that wrote none
/// is no round to judge, and is not taken for an empty one.
fn read(path: impl AsRef<Path>) -> Result<String, String> {
    let path = path.as_ref();
    fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))
}

/// The diff of `path` adding `body`.
fn section(path: &str, body: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-old\n+{body}\n"
    )
}

/// Lays out the work directory of a review in `workdir`, the changed file
/// adding `body`: the bundle's dispatch, diffs and contexts, and the pull
/// request's diff.
fn lay(checkout: &Checkout, workdir: &Path, body: &str) -> Result<(), String> {
    review_runs::prepare(checkout, workdir)?;
    let mut whole = String::new();
    for (name, files) in FILES {
        let diff: String = files
            .iter()
            .map(|f| section(f, if *f == CHANGED { body } else { "same" }))
            .collect();
        put(&workdir.join(format!("review/diffs/{name}.diff")), &diff)?;
        let context = workdir.join(format!("review/context/{name}.md"));
        put(&context, "context\n")?;
        whole.push_str(&diff);
    }

    put(&workdir.join("pr.diff"), &whole)
}

/// Runs `review-run` in `workdir` with `extra`: what it printed.
fn run(host: &ControlHost, workdir: &Path, extra: &[String]) -> Result<String, String> {
    let mut args = vec!["--workdir".to_owned(), workdir.display().to_string()];
    args.extend(extra.iter().cloned());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = review_run::cli::run(host, args, &mut out, &mut err);
    let err = String::from_utf8_lossy(&err);
    if code != review_run::cli::EXIT_OK {
        return Err(format!(
            "review-run exited {code}: {}",
            err.lines().last().unwrap_or_default()
        ));
    }

    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// What `review-run` printed for `key`.
fn output<'a>(out: &'a str, key: &str) -> Option<&'a str> {
    out.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

/// The flags that hand a review the previous one's findings `previous`
/// and round `round`, whose head is an ancestor when `ancestor`.
fn flags(previous: &Path, round: &Path, ancestor: bool) -> Vec<String> {
    let said = if ancestor { "yes" } else { "no" };
    [
        "--head-sha",
        NEXT,
        "--previous",
        &previous.display().to_string(),
        "--round",
        &round.display().to_string(),
        "--round-ancestor",
        said,
    ]
    .map(str::to_owned)
    .into()
}

/// Writes the previous review's findings, a blocking one on each of
/// `paths`, to `dir`.
fn previous(dir: &Path, paths: &[&str]) -> Result<PathBuf, String> {
    let found: Vec<Tracked> = paths.iter().map(|p| blocking(p)).collect();
    let file = dir.join("findings.json");
    let text = serde_json::to_string(&found).map_err(|e| format!("encode the findings: {e}"))?;
    put(&file, &text)?;

    Ok(file)
}

/// What the first review did.
pub struct First<'a> {
    /// What `review-run` printed.
    pub out: &'a str,
    /// The round it kept.
    pub round: &'a Round,
}

/// What is wrong with the first review of a pull request: a full round
/// that keeps its head and a digest of each of the 4 files it
/// changes.
#[must_use]
pub fn first_problems(first: &First) -> Vec<String> {
    if output(first.out, "round") == Some("full")
        && first.round.head == FIRST
        && first.round.files.len() == 4
    {
        return Vec::new();
    }

    vec![format!(
        "the first review is not a full round keeping its head and the digest of each of 4 files: {}",
        first.out
    )]
}

/// What an interdiff round did.
pub struct Inter<'a> {
    /// The agents it ran.
    pub ran: &'a BTreeSet<String>,
    /// What `review-run` printed.
    pub out: &'a str,
    /// The outcome it wrote.
    pub outcome: &'a ReviewOutcome,
    /// The head of the round it kept, when that read.
    pub kept: Option<&'a str>,
    /// What it added to the job summary.
    pub summary: &'a str,
}

/// What is wrong with an interdiff round of one changed file with a
/// blocking finding open on another: it runs only the changed file's
/// specialist and its generalist, requests changes, says it is an
/// interdiff round, carries the open finding marked carried and keeps
/// the round of its own head.
#[must_use]
pub fn inter_problems(inter: &Inter) -> Vec<String> {
    let mut problems = Vec::new();
    let want: BTreeSet<String> = ["lang-rust", "review-code"].map(String::from).into();
    if *inter.ran != want {
        problems.push(format!(
            "an interdiff round ran {:?}, not only the changed file's specialist and its generalist",
            inter.ran
        ));
    }
    if output(inter.out, "round") != Some("interdiff")
        || !inter.out.starts_with("verdict=request_changes\n")
    {
        problems.push(format!(
            "an interdiff round with a carried blocking finding does not request changes as one: {}",
            inter.out
        ));
    }
    // Its handle comes first (ENG-37).
    let marked = format!("] {CARRIED}");
    let carried = inter
        .outcome
        .findings
        .iter()
        .any(|f| f.path == KEPT && f.body.contains(&marked));
    if !inter.outcome.interdiff || !carried {
        problems.push("an interdiff round does not say it is one and carry the open finding on the file it did not dispatch, marked carried".to_owned());
    }
    let said = format!(
        "interdiff round: 1 file(s) dispatched, 3 not dispatched: {:?}",
        KEPT
    );
    if !inter
        .summary
        .contains("interdiff round: 1 file(s) dispatched")
        || !inter.summary.contains(&format!("{KEPT:?}"))
    {
        problems.push(format!("an interdiff round does not say in the job summary its mode and each file it did not dispatch ({said})"));
    }
    if inter.kept != Some(NEXT) {
        problems.push("an interdiff round keeps no round of its own head".to_owned());
    }

    problems
}

/// What an interdiff round of a file the pull request dropped did.
pub struct Dropped<'a> {
    /// What `review-run` printed.
    pub out: &'a str,
    /// The outcome it wrote.
    pub outcome: &'a ReviewOutcome,
    /// What it added to the job summary.
    pub summary: &'a str,
}

/// What is wrong with an interdiff round of a file the pull request no
/// longer changes, with a blocking finding open on it and no specialist
/// left to check it: the finding is carried, marked carried, never lost,
/// the round requests changes, and the job summary names the file as not
/// dispatched.
#[must_use]
pub fn dropped_problems(dropped: &Dropped) -> Vec<String> {
    let mut problems = Vec::new();
    let marked = format!("] {CARRIED}");
    let carried = dropped
        .outcome
        .findings
        .iter()
        .any(|f| f.path == DROPPED && f.body.contains(&marked));
    if output(dropped.out, "round") != Some("interdiff")
        || !dropped.out.starts_with("verdict=request_changes\n")
        || !dropped.outcome.interdiff
        || !carried
    {
        problems.push(format!(
            "an interdiff round loses the open finding on a file the pull request dropped instead of carrying it, marked carried: {}",
            dropped.out
        ));
    }
    if !dropped.summary.contains(&format!("{DROPPED:?}")) {
        problems.push("an interdiff round does not say in the job summary that it did not dispatch a file the pull request dropped".to_owned());
    }

    problems
}

/// What a round gave its agents and wrote.
#[derive(Debug, Clone)]
pub struct Told {
    /// What `review-run` printed.
    pub out: String,
    /// The outcome it wrote.
    pub outcome: ReviewOutcome,
    /// What its agents were given: each diff, review context and weighing
    /// pack, by its path, and each agent's command, by its name.
    pub given: BTreeMap<String, String>,
}

/// What is wrong with the round `ruled`, stakeholder rulings having
/// settled the previous review's blocking findings on [`CHANGED`] and
/// [`SETTLED`] and left the one on [`KEPT`] open, beside `open`, the same
/// round with no ruling: it must be an interdiff round, have the first
/// checked again and carry the second as the nit it is, and give its
/// agents what they get with no ruling to the byte, so none of them is
/// told that a finding is settled (ENG-37).
#[must_use]
pub fn settled_problems(open: &Told, ruled: &Told) -> Vec<String> {
    let mut problems = Vec::new();
    if output(&ruled.out, "round") != Some("interdiff") {
        problems.push(format!(
            "a review with a finding open beside the settled ones is no interdiff round: {}",
            ruled.out
        ));
    }
    let again = format!("- `{CHANGED}:");
    if !ruled.given.values().any(|text| text.contains(&again)) {
        problems.push("a settled finding on a changed file is not checked again".to_owned());
    }
    let carried = ruled.outcome.findings.iter().any(|f| {
        f.path == SETTLED && f.severity != review_gate::BLOCKING && f.body.contains(CARRIED)
    });
    if !carried {
        problems.push(
            "a settled finding on a file that did not change is not carried as a nit".to_owned(),
        );
    }
    let names: BTreeSet<&String> = open.given.keys().chain(ruled.given.keys()).collect();
    for name in names {
        if open.given.get(name) != ruled.given.get(name) {
            problems.push(format!(
                "an agent is told that a finding is settled: {name} is not what it is with no \
                 ruling"
            ));
        }
    }

    problems
}

/// What a review that followed an interdiff round did.
pub struct Followed<'a> {
    /// How many agents ran in all.
    pub runs: usize,
    /// What `review-run` printed.
    pub out: &'a str,
    /// Whether the outcome it wrote says it is an interdiff round.
    pub interdiff: bool,
    /// Whether the specialists' diffs hold their whole files again.
    pub restored: bool,
}

/// What is wrong with an interdiff round whose blocking finding was on the
/// changed file and was not found again: the same run goes on to a full
/// round of every agent, whose outcome approves and says it is no
/// interdiff round, and which read the specialists' whole diffs.
#[must_use]
pub fn followed_problems(followed: &Followed) -> Vec<String> {
    let mut problems = Vec::new();
    if followed.runs != SOME + ALL
        || output(followed.out, "round") != Some("full")
        || !followed.out.starts_with("verdict=approve\n")
    {
        problems.push(format!(
            "an interdiff round that leaves no open blocking finding is not followed by a full round of all {ALL} agents that approves ({} runs): {}",
            followed.runs, followed.out
        ));
    }
    if followed.interdiff {
        problems.push("the outcome of a review that followed an interdiff round with a full one says it is an interdiff round".to_owned());
    }
    if !followed.restored {
        problems.push("the full round that follows an interdiff round reads a diff the interdiff round narrowed".to_owned());
    }

    problems
}

/// What is wrong with the review `case` that must be a full round of all
/// agents and no other round, having run `runs` and printed `out`,
/// counting `unread` round records that did not read.
#[must_use]
pub fn full_problems(case: &str, (runs, out): (usize, &str), unread: &str) -> Vec<String> {
    if runs == ALL
        && output(out, "round") == Some("full")
        && output(out, "round_unreadable") == Some(unread)
    {
        return Vec::new();
    }

    vec![format!(
        "{case} does not make a full round of all {ALL} agents and no other ({runs} runs) counting its unreadable records as {unread}: {out}"
    )]
}

/// What is wrong with the first review of a pull request that its cost cap
/// cut off before any agent ran, having printed `out` and kept `round`: it
/// keeps its head and no digest, and counts the round as unreadable, so
/// the next review is a full round and takes its notices for no finding.
#[must_use]
pub fn capped_problems(out: &str, round: &Round) -> Vec<String> {
    if round.head == FIRST && round.files.is_empty() && output(out, "round_unreadable") == Some("1")
    {
        return Vec::new();
    }

    vec![format!(
        "a review cut off by the cost cap keeps digests, or does not count its round as not kept: {out}"
    )]
}

/// What is wrong with the rounds of a pull request reviewed twice, or why
/// a review could not run.
#[must_use]
pub fn round_problems(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    match rounds(checkout, workdir) {
        Ok(problems) => problems,
        Err(e) => vec![format!("the rounds of a pull request reviewed twice: {e}")],
    }
}

/// [`round_problems`], or why a review could not run.
fn rounds(checkout: &Checkout, workdir: &Path) -> Result<Vec<String>, String> {
    let first = workdir.join("first");
    lay(checkout, &first, "same")?;
    let head = ["--head-sha".to_owned(), FIRST.to_owned()];
    let out = run(&ControlHost::default(), &first, &head)?;
    let kept = fs::read_to_string(first.join(ROUND)).map_err(|e| format!("read the round: {e}"))?;
    let round = Round::parse(&kept)?;
    let mut problems = first_problems(&First {
        out: &out,
        round: &round,
    });
    let hold = workdir.join("hold");
    let (record, bad) = (hold.join("round.json"), hold.join("bad.json"));
    put(&record, &kept)?;
    put(&bad, "{")?;
    let capped = workdir.join("capped");
    lay(checkout, &capped, "same")?;
    let mut cap = head.to_vec();
    cap.extend(["--spent-before".to_owned(), "1000".to_owned()]);
    let out = run(&ControlHost::default(), &capped, &cap)?;
    let kept = read(capped.join(ROUND))?;
    problems.extend(capped_problems(&out, &Round::parse(&kept)?));
    let cut = hold.join("capped.json");
    put(&cut, &kept)?;
    problems.extend(inter_round(checkout, &workdir.join("inter"), &record)?);
    problems.extend(dropped_round(checkout, &workdir.join("dropped"), &record)?);
    problems.extend(settled_round(checkout, &workdir.join("settled"), &record)?);
    let followed = workdir.join("followed");
    problems.extend(followed_round(checkout, &followed, &record)?);
    let ruled = rule_on(&hold, &[blocking(KEPT).fid.handle()])?;
    for (case, round, ancestor, rulings, unread) in [
        (
            "a previous head that is no ancestor",
            &record,
            false,
            None,
            "0",
        ),
        ("a round record that does not read", &bad, true, None, "1"),
        (
            "a previous review cut off by the cost cap",
            &cut,
            true,
            None,
            "0",
        ),
        (
            "a previous review whose blocking finding a stakeholder ruling settled",
            &record,
            true,
            Some(&ruled),
            "0",
        ),
    ] {
        let dir = workdir.join(case.replace(' ', "-"));
        lay(checkout, &dir, "changed")?;
        let found = previous(&dir, &[KEPT])?;
        let host = ControlHost::default();
        let mut given = flags(&found, round, ancestor);
        given.extend(rulings.map(|file| format!("--rulings={file}")));
        let out = run(&host, &dir, &given)?;
        problems.extend(full_problems(case, (host.commands().len(), &out), unread));
    }

    Ok(problems)
}

/// The interdiff round of a file changed since the first review, with the
/// previous review's blocking finding open on another.
fn inter_round(checkout: &Checkout, dir: &Path, record: &Path) -> Result<Vec<String>, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[KEPT])?;
    let host = ControlHost::default();
    let summary = dir.join("summary.md");
    let mut extra = flags(&found, record, true);
    extra.extend(["--summary".to_owned(), summary.display().to_string()]);
    let out = run(&host, dir, &extra)?;
    let summary = read(&summary)?;
    let ran = host.commands().iter().map(agent_of).collect();
    let outcome = outcome(dir)?;
    let kept = read(dir.join(ROUND))?;
    let kept = Round::parse(&kept).map(|r| r.head);

    Ok(inter_problems(&Inter {
        ran: &ran,
        out: &out,
        outcome: &outcome,
        kept: kept.as_deref().ok(),
        summary: &summary,
    }))
}

/// The interdiff round of a pull request that dropped a file the previous
/// review held a blocking finding on.
fn dropped_round(checkout: &Checkout, dir: &Path, record: &Path) -> Result<Vec<String>, String> {
    lay(checkout, dir, "same")?;
    let (gone, kept) = (
        section(DROPPED, "same"),
        fs::read_to_string(dir.join("pr.diff")),
    );
    let whole = kept.map_err(|e| format!("read the diff: {e}"))?;
    put(&dir.join("pr.diff"), &whole.replace(&gone, ""))?;
    put(&dir.join("review/diffs/test-engineer-unit.diff"), "")?;
    let found = previous(dir, &[DROPPED])?;
    let summary = dir.join("summary.md");
    let mut extra = flags(&found, record, true);
    extra.extend(["--summary".to_owned(), summary.display().to_string()]);
    let out = run(&ControlHost::default(), dir, &extra)?;
    let summary = read(&summary)?;
    let outcome = outcome(dir)?;

    Ok(dropped_problems(&Dropped {
        out: &out,
        outcome: &outcome,
        summary: &summary,
    }))
}

/// The interdiff round of a file changed since the first review, two of
/// the previous review's three blocking findings settled by a stakeholder
/// ruling each, beside the same round with no ruling.
fn settled_round(checkout: &Checkout, dir: &Path, record: &Path) -> Result<Vec<String>, String> {
    let open = told(checkout, &dir.join("open"), record, None)?;
    let handles = [CHANGED, SETTLED].map(|path| blocking(path).fid.handle());
    let rulings = rule_on(dir, &handles)?;
    let ruled = told(checkout, &dir.join("ruled"), record, Some(&rulings))?;

    Ok(settled_problems(&open, &ruled))
}

/// The round in `dir` of a file changed since the first review, given the
/// rulings in the file `rulings`, when there is one, the previous review
/// holding a blocking finding on that file and on two that did not change.
fn told(
    checkout: &Checkout,
    dir: &Path,
    record: &Path,
    rulings: Option<&str>,
) -> Result<Told, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[CHANGED, SETTLED, KEPT])?;
    let host = ControlHost::default();
    let mut extra = flags(&found, record, true);
    extra.extend(rulings.map(|file| format!("--rulings={file}")));
    let out = run(&host, dir, &extra)?;
    let own = dir.display().to_string();
    let mut given = given_in(dir)?;
    let commands = host.commands();
    given.extend(
        commands
            .iter()
            .map(|c| (agent_of(c), c.args.join("\n").replace(&own, "."))),
    );
    let outcome = outcome(dir)?;

    Ok(Told {
        out,
        outcome,
        given,
    })
}

/// The files the review in `dir` gave its agents, each by its path there.
///
/// # Errors
///
/// Fails naming the directory of [`GIVEN`] it cannot list or the file it
/// cannot read.
fn given_in(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut given = BTreeMap::new();
    for rel in GIVEN {
        let entries: Vec<fs::DirEntry> = fs::read_dir(dir.join(rel))
            .and_then(Iterator::collect)
            .map_err(|e| format!("list {rel}: {e}"))?;
        for entry in entries {
            let name = format!("{rel}/{}", entry.file_name().display());
            given.insert(name, read(entry.path())?);
        }
    }

    Ok(given)
}

/// The interdiff round whose blocking finding was on the changed file and
/// is not found again, followed in the same run by a full round.
fn followed_round(checkout: &Checkout, dir: &Path, record: &Path) -> Result<Vec<String>, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[CHANGED])?;
    let host = ControlHost::default();
    let out = run(&host, dir, &flags(&found, record, true))?;
    let outcome = read(dir.join(review_run::OUTCOME))?;
    let diff = read(dir.join("review/diffs/lang-rust.diff"))?;

    Ok(followed_problems(&Followed {
        runs: host.commands().len(),
        out: &out,
        interdiff: review_gate::parse_outcome(&outcome).is_ok_and(|o| o.interdiff),
        restored: diff.contains("src/b.rs"),
    }))
}

#[cfg(test)]
mod tests;
