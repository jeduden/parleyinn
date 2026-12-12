//! `review-run` on the work directory of a pull request reviewed twice,
//! with a stand-in for the `claude` command line (ENG-47): the first
//! review keeps its round, the next reads only what changed since. The
//! runs are observed; what each observation must be is judged by the
//! functions beside them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use review_gate::ReviewOutcome;
use review_run::carry::{CARRY, Kept};
use review_run::findings::Tracked;
use review_run::interdiff::{CARRIED, ROUND, Round};

use super::blocking;
use crate::Checkout;
use crate::review_controls::ControlHost;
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
/// and round `round`, whose head is an ancestor when `ancestor`, and its
/// generalists' answers `carry`, when it kept some.
fn flags(previous: &Path, round: &Path, ancestor: bool, carry: Option<&Path>) -> Vec<String> {
    let said = if ancestor { "yes" } else { "no" };
    let mut flags: Vec<String> = [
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
    .into();
    if let Some(carry) = carry {
        flags.extend(["--carry".to_owned(), carry.display().to_string()]);
    }

    flags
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
    /// The generalists' answers it kept.
    pub kept: &'a Kept,
}

/// What is wrong with the first review of a pull request: a full round
/// that keeps its head and a digest of each of the 4 files it
/// changes, and each of its 2 generalists' answers with the dispatch it
/// weighed under.
#[must_use]
pub fn first_problems(first: &First) -> Vec<String> {
    let answered = ["review-code", "review-spec"]
        .iter()
        .all(|g| first.kept.answers.get(*g).is_some_and(|a| a.head == FIRST));
    if output(first.out, "round") == Some("full")
        && first.round.head == FIRST
        && first.round.files.len() == 4
        && first.kept.head == FIRST
        && first.kept.dispatch.len() == 2
        && answered
    {
        return Vec::new();
    }

    vec![format!(
        "the first review is not a full round keeping its head, the digest of each of 4 files and the answer of each of 2 generalists: {}",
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
    /// The agents whose answer it consulted.
    pub consulted: &'a BTreeSet<String>,
    /// The weighing pack of the generalist that ran.
    pub pack: &'a str,
    /// The generalists' answers it kept.
    pub kept_answers: &'a Kept,
}

/// What is wrong with an interdiff round of one changed file with a
/// blocking finding open on another: it runs only the changed file's
/// specialist and its generalist, requests changes, says it is an
/// interdiff round, carries the open finding marked carried and keeps
/// the round of its own head. The generalist none of whose specialists it
/// dispatched is carried, named as carried from the first head and
/// counted, never consulted and kept as it stood; the one that runs is
/// handed its answer on the first head in its weighing pack.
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
    let carried = inter
        .outcome
        .findings
        .iter()
        .any(|f| f.path == KEPT && f.body.starts_with(CARRIED));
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
    problems.extend(carried_problems(inter));

    problems
}

/// What is wrong with how an interdiff round that was handed the first
/// review's answers treated its generalists.
fn carried_problems(inter: &Inter) -> Vec<String> {
    let mut problems = Vec::new();
    if output(inter.out, "carried") != Some("1") || output(inter.out, "carry_fallback") != Some("0")
    {
        problems.push(format!(
            "an interdiff round does not count the generalist it carried, and none run for want of an answer: {}",
            inter.out
        ));
    }
    if !inter
        .summary
        .contains(&format!("review-spec (carried from {FIRST})"))
    {
        problems.push("an interdiff round does not say in the job summary which generalist it carried and from which head".to_owned());
    }
    if inter.consulted.contains("review-spec") {
        problems.push(
            "an interdiff round counts a carried generalist's answer among the agents it consulted"
                .to_owned(),
        );
    }
    if !inter
        .pack
        .contains(&format!("## Your answer on the previous head {FIRST}"))
    {
        problems.push("an interdiff round does not hand the generalist that runs its answer on the previous head in its weighing pack".to_owned());
    }
    let held = |g: &str, head: &str| {
        inter
            .kept_answers
            .answers
            .get(g)
            .is_some_and(|a| a.head == head)
    };
    if !held("review-spec", FIRST) || !held("review-code", NEXT) {
        problems.push("an interdiff round does not keep the carried answer of its own head and the new one of this head".to_owned());
    }

    problems
}

/// What an interdiff round did for a generalist with an open finding of
/// its own at the changed file, though none of its specialists is
/// dispatched.
pub struct Rerun<'a> {
    /// The agents it ran.
    pub ran: &'a BTreeSet<String>,
    /// What `review-run` printed.
    pub out: &'a str,
    /// The weighing pack of that generalist.
    pub pack: &'a str,
}

/// What is wrong with that round: the generalist runs, with its answer on
/// the first head in its pack, and none is carried or counted as run for
/// want of an answer.
#[must_use]
pub fn rerun_problems(rerun: &Rerun) -> Vec<String> {
    let want: BTreeSet<String> = ["lang-rust", "review-code", "review-spec"]
        .map(String::from)
        .into();
    let mut problems = Vec::new();
    if *rerun.ran != want
        || output(rerun.out, "carried") != Some("0")
        || output(rerun.out, "carry_fallback") != Some("0")
    {
        problems.push(format!(
            "a generalist with an open finding of its own at a changed file is not run again, or is counted as carried or as run for want of an answer: {} ran, {}",
            rerun.ran.len(),
            rerun.out
        ));
    }
    if !rerun
        .pack
        .contains(&format!("## Your answer on the previous head {FIRST}"))
    {
        problems.push("a generalist run again for its own open finding at a changed file is not handed its answer on the previous head".to_owned());
    }

    problems
}

/// What an interdiff round handed no generalists' answers did.
pub struct Fallback<'a> {
    /// The agents it ran.
    pub ran: &'a BTreeSet<String>,
    /// What `review-run` printed.
    pub out: &'a str,
    /// The outcome it wrote.
    pub outcome: &'a ReviewOutcome,
}

/// What is wrong with an interdiff round of a previous review that kept
/// no generalists' answers: each generalist runs normally, so
/// the one that would have been carried runs too, the round counts each
/// as run for want of an answer, and it still requests changes.
#[must_use]
pub fn fallback_problems(fallback: &Fallback) -> Vec<String> {
    let want: BTreeSet<String> = ["lang-rust", "review-code", "review-spec"]
        .map(String::from)
        .into();
    if *fallback.ran == want
        && output(fallback.out, "carried") == Some("0")
        && output(fallback.out, "carry_fallback") == Some("2")
        && fallback.out.starts_with("verdict=request_changes\n")
        && fallback.outcome.interdiff
    {
        return Vec::new();
    }

    vec![format!(
        "an interdiff round with no answer of a generalist to carry does not run it normally, counted: {} ran, {}",
        fallback.ran.len(),
        fallback.out
    )]
}

/// What an interdiff round of a file the pull request dropped did.
pub struct Dropped<'a> {
    /// The agents it ran.
    pub ran: &'a BTreeSet<String>,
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
/// dispatched. No specialist is left to check it, so it stands as it stood
/// and each generalist is carried, not run.
#[must_use]
pub fn dropped_problems(dropped: &Dropped) -> Vec<String> {
    let mut problems = Vec::new();
    let carried = dropped
        .outcome
        .findings
        .iter()
        .any(|f| f.path == DROPPED && f.body.starts_with(CARRIED));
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
    if !dropped.ran.is_empty() || output(dropped.out, "carried") != Some("2") {
        problems.push(format!(
            "an interdiff round runs {:?} for a dropped file no specialist is left to check, and its open finding is carried as it stood: both generalists are carried, none run: {}",
            dropped.ran, dropped.out
        ));
    }
    if !dropped.summary.contains(&format!("{DROPPED:?}")) {
        problems.push("an interdiff round does not say in the job summary that it did not dispatch a file the pull request dropped".to_owned());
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
/// agents, having run `runs` and printed `out`, counting `unread` round
/// records that did not read.
#[must_use]
pub fn full_problems(case: &str, (runs, out): (usize, &str), unread: &str) -> Vec<String> {
    if runs == ALL
        && output(out, "round") == Some("full")
        && output(out, "round_unreadable") == Some(unread)
    {
        return Vec::new();
    }

    vec![format!(
        "{case} does not make a full round of all {ALL} agents counting its unreadable records as {unread}: {out}"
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
    let answers = read(first.join(CARRY))?;
    let answered: Kept = serde_json::from_str(&answers).map_err(|e| format!("{CARRY}: {e}"))?;
    let mut problems = first_problems(&First {
        out: &out,
        round: &round,
        kept: &answered,
    });
    let hold = workdir.join("hold");
    let (record, bad) = (hold.join("round.json"), hold.join("bad.json"));
    put(&record, &kept)?;
    let carry = hold.join("generalists.json");
    put(&carry, &answers)?;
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
    let held = (record.as_path(), carry.as_path());
    problems.extend(inter_round(checkout, &workdir.join("inter"), held)?);
    problems.extend(unanswered_round(
        checkout,
        &workdir.join("unanswered"),
        &record,
    )?);
    problems.extend(rerun_round(checkout, &workdir.join("rerun"), held)?);
    problems.extend(dropped_round(checkout, &workdir.join("dropped"), held)?);
    let followed = workdir.join("followed");
    problems.extend(followed_round(checkout, &followed, held)?);
    for (case, round, ancestor, unread) in [
        ("a previous head that is no ancestor", &record, false, "0"),
        ("a round record that does not read", &bad, true, "1"),
        ("a previous review cut off by the cost cap", &cut, true, "0"),
    ] {
        let dir = workdir.join(case.replace(' ', "-"));
        lay(checkout, &dir, "changed")?;
        let found = previous(&dir, &[KEPT])?;
        let host = ControlHost::default();
        let out = run(&host, &dir, &flags(&found, round, ancestor, None))?;
        problems.extend(full_problems(case, (host.commands().len(), &out), unread));
    }

    Ok(problems)
}

/// The interdiff round of a file changed since the first review, with the
/// previous review's blocking finding open on another.
fn inter_round(
    checkout: &Checkout,
    dir: &Path,
    (record, carry): (&Path, &Path),
) -> Result<Vec<String>, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[KEPT])?;
    let host = ControlHost::default();
    let summary = dir.join("summary.md");
    let mut extra = flags(&found, record, true, Some(carry));
    extra.extend(["--summary".to_owned(), summary.display().to_string()]);
    let out = run(&host, dir, &extra)?;
    let summary = read(&summary)?;
    let ran = host.commands().iter().map(agent_of).collect();
    let outcome = read(dir.join(review_run::OUTCOME))?;
    let outcome = review_gate::parse_outcome(&outcome).map_err(|e| e.to_string())?;
    let kept = read(dir.join(ROUND))?;
    let kept = Round::parse(&kept).map(|r| r.head);
    let consulted = read(dir.join(review_run::CONSULTED))?;
    let consulted = review_gate::parse_consulted(&consulted).map_err(|e| e.to_string())?;
    let pack = read(dir.join("review/packs/review-code.md"))?;
    let answers = read(dir.join(CARRY))?;
    let answers: Kept = serde_json::from_str(&answers).map_err(|e| format!("{CARRY}: {e}"))?;

    Ok(inter_problems(&Inter {
        ran: &ran,
        out: &out,
        outcome: &outcome,
        kept: kept.as_deref().ok(),
        summary: &summary,
        consulted: &consulted,
        pack: &pack,
        kept_answers: &answers,
    }))
}

/// The interdiff round of a file changed since the first review, with a
/// blocking finding of the spec generalist open on it, though none of its
/// specialists reads that file.
fn rerun_round(
    checkout: &Checkout,
    dir: &Path,
    (record, carry): (&Path, &Path),
) -> Result<Vec<String>, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[KEPT])?;
    let text = read(&found)?;
    let mut open: Vec<Tracked> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    open.push(Tracked {
        agent: "review-spec".to_owned(),
        ..blocking(CHANGED)
    });
    put(
        &found,
        &serde_json::to_string(&open).map_err(|e| e.to_string())?,
    )?;
    let host = ControlHost::default();
    let out = run(&host, dir, &flags(&found, record, true, Some(carry)))?;
    let ran = host.commands().iter().map(agent_of).collect();
    // A generalist that did not run left no pack: named by what ran.
    let pack = fs::read_to_string(dir.join("review/packs/review-spec.md")).unwrap_or_default();

    Ok(rerun_problems(&Rerun {
        ran: &ran,
        out: &out,
        pack: &pack,
    }))
}

/// The interdiff round of a file changed since the first review, handed
/// no generalists' answers.
fn unanswered_round(checkout: &Checkout, dir: &Path, record: &Path) -> Result<Vec<String>, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[KEPT])?;
    let host = ControlHost::default();
    let out = run(&host, dir, &flags(&found, record, true, None))?;
    let ran = host.commands().iter().map(agent_of).collect();
    let outcome = read(dir.join(review_run::OUTCOME))?;
    let outcome = review_gate::parse_outcome(&outcome).map_err(|e| e.to_string())?;

    Ok(fallback_problems(&Fallback {
        ran: &ran,
        out: &out,
        outcome: &outcome,
    }))
}

/// The interdiff round of a pull request that dropped a file the previous
/// review held a blocking finding on.
fn dropped_round(
    checkout: &Checkout,
    dir: &Path,
    (record, carry): (&Path, &Path),
) -> Result<Vec<String>, String> {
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
    let mut extra = flags(&found, record, true, Some(carry));
    extra.extend(["--summary".to_owned(), summary.display().to_string()]);
    let host = ControlHost::default();
    let out = run(&host, dir, &extra)?;
    let ran = host.commands().iter().map(agent_of).collect();
    let summary = read(&summary)?;
    let outcome = read(dir.join(review_run::OUTCOME))?;
    let outcome = review_gate::parse_outcome(&outcome).map_err(|e| e.to_string())?;

    Ok(dropped_problems(&Dropped {
        ran: &ran,
        out: &out,
        outcome: &outcome,
        summary: &summary,
    }))
}

/// The interdiff round whose blocking finding was on the changed file and
/// is not found again, followed in the same run by a full round.
fn followed_round(
    checkout: &Checkout,
    dir: &Path,
    (record, carry): (&Path, &Path),
) -> Result<Vec<String>, String> {
    lay(checkout, dir, "changed")?;
    let found = previous(dir, &[CHANGED])?;
    let host = ControlHost::default();
    let out = run(&host, dir, &flags(&found, record, true, Some(carry)))?;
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
