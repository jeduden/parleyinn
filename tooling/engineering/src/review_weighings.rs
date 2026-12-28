//! ENG-41: how the review's runner reads a generalist's weighing. It
//! reads it from the generalist's whole run log, each weighing line
//! stated as it went, the last at a place standing, then its final
//! answer, and it decides itself, not by what the generalist says of its
//! scope, that a weighing is partial when a place a specialist's
//! accepted report names is weighed nowhere. The check runs `review-run`
//! five times on a work directory with a stand-in for the `claude` command
//! line whose specialist states one finding: once with a generalist
//! that states its weighing of that finding in a message before its
//! final answer, a sentence on its scope alone, which must approve with
//! the nit it kept; once with one that does the same at the place
//! spelled in the pull request's tree, which must approve with the nit
//! kept at the place; once with one that weighs another place and says
//! its scope is whole, which must request changes naming the place it
//! weighed nowhere and the generalist as not reviewed; once with one
//! whose line names the finding's file in a range wider than
//! [`review_run::outcome::MAX_RANGE`] lines, which covers its first line
//! alone and so must be decided partial the same way; and once with one
//! that states a blocking finding at the place and then a nit there,
//! which must request changes on the blocking finding, kept beside the
//! nit. It also runs one whose line names the finding's file in a range
//! of [`review_run::outcome::MAX_RANGE`] lines holding it, which must
//! approve with the generalist reviewed, and one whose range is a line
//! longer, which names its first line alone and so must be decided
//! partial. Apart from these, the generalist must be told to read its
//! specialist's report from its file, its prompt holding none of the
//! report's text; and, given an answer store, the review must store the
//! specialist's answer but not the partial weighing, so the next review
//! takes the one and runs the generalist again.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use review_eval::host::{Command, Host, Output};

use crate::Checkout;
use crate::review_answers::key_in;
use crate::review_refusals::{GENERALIST, SPECIALIST, prepare};
use crate::review_runs::{agent_of, prompt_of};

/// The place the specialist's finding is at.
pub const PLACE: &str = "src/a.rs:1";

/// A weighing line, but for its source, that weighs the finding at
/// [`PLACE`].
pub const WHOLE: &str = "src/a.rs:1 — nit — a hook panics";
/// [`WHOLE`] at [`PLACE`] spelled in the pull request's tree, as a
/// generalist that read the file there writes it.
pub const IN_TREE: &str = "pr-head/src/a.rs:1 — nit — a hook panics";
/// One at another place, naming none.
pub const ELSEWHERE: &str = "src/z.rs:9 — nit — a hook panics";
/// One at another place, naming [`PLACE`]'s file in a range past
/// [`review_run::outcome::MAX_RANGE`] lines, which covers its first
/// line alone.
pub const WIDE: &str = "src/z.rs:9 — nit — a hook panics, as all of src/a.rs:0-9999";

/// One at another place, naming [`PLACE`]'s file in a range of
/// [`review_run::outcome::MAX_RANGE`] lines that holds it after its
/// first line.
pub const RANGED: &str = "src/z.rs:9 — nit — a hook panics, as all of src/a.rs:0-19";
/// [`RANGED`] a line longer, which names its first line alone.
pub const PAST_RANGE: &str = "src/z.rs:9 — nit — a hook panics, as all of src/a.rs:0-20";

/// A blocking finding at [`PLACE`], then a nit there: a second, lesser
/// point, which must leave the blocking finding standing.
pub const STANDING: &str =
    "src/a.rs:1 — blocking — a hook panics\nsrc/a.rs:1 — nit — its name is long";

/// The finding the specialist states at [`PLACE`].
pub const STATED: &str = "src/a.rs:1 — if not addressed: a hook panics — I9";

/// A stand-in for the `claude` command line: the specialist states
/// [`STATED`], or the line it is given ([`WeighingHost::stating`]), and
/// answers its outcome line; the generalist states its
/// weighing in one message, each line of `weighs` then its source, and
/// answers a sentence on its scope alone, or, `in_answer`, answers its
/// weighing and then that sentence, as its instructions ask. It keeps
/// each run's agent and prompt.
#[derive(Debug, Default)]
pub struct WeighingHost {
    pub weighs: &'static str,
    pub in_answer: bool,
    stated: Option<&'static str>,
    again: Option<&'static str>,
    runs: Mutex<Vec<(String, String)>>,
}

impl WeighingHost {
    /// A stand-in whose generalist weighs as `weighs` as it goes.
    #[must_use]
    pub fn new(weighs: &'static str) -> Self {
        Self {
            weighs,
            in_answer: false,
            stated: None,
            again: None,
            runs: Mutex::default(),
        }
    }

    /// The stand-in, its specialist stating `line` in place of
    /// [`STATED`].
    #[must_use]
    pub fn stating(self, line: &'static str) -> Self {
        Self {
            stated: Some(line),
            ..self
        }
    }

    /// The stand-in, its generalist answering `line` in place of its
    /// weighing on every run after its first.
    #[must_use]
    pub fn asked_again(self, line: &'static str) -> Self {
        Self {
            again: Some(line),
            ..self
        }
    }

    /// A stand-in whose generalist answers its weighing, `weighs`.
    #[must_use]
    pub fn answering(weighs: &'static str) -> Self {
        Self {
            in_answer: true,
            ..Self::new(weighs)
        }
    }

    /// The prompt of each run of `agent`, in the order they started.
    #[must_use]
    pub fn prompts(&self, agent: &str) -> Vec<String> {
        self.runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(name, _)| name == agent)
            .map(|(_, prompt)| prompt.clone())
            .collect()
    }
}

impl Host for WeighingHost {
    fn run(&self, command: &Command) -> Result<Output, String> {
        if let Some(out) = crate::review_runs::version(command) {
            return Ok(out);
        }
        self.runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((agent_of(command), prompt_of(command)));
        let (texts, result) = if agent_of(command) == GENERALIST {
            let scope = format!("{GENERALIST} weighed its whole scope.");
            let weighs = match self.again {
                Some(line) if self.prompts(GENERALIST).len() > 1 => line,
                _ => self.weighs,
            };
            let weighed: Vec<String> = weighs
                .lines()
                .map(|line| format!("{line} — {SPECIALIST}"))
                .collect();
            if self.in_answer {
                let answer = format!("{}\n{scope}", weighed.join("\n"));
                (vec![answer.clone()], answer)
            } else {
                (vec![weighed.join("\n"), scope.clone()], scope)
            }
        } else {
            let outcome = "outcome: findings — one finding.".to_owned();
            let stated = self.stated.unwrap_or(STATED).to_owned();
            (vec![stated, outcome.clone()], outcome)
        };
        let log = command
            .stdout_to
            .as_deref()
            .ok_or("the run logs to no file")?;
        let calls: Vec<String> = texts
            .iter()
            .enumerate()
            .map(|(at, text)| {
                serde_json::json!({"type": "assistant", "parent_tool_use_id": null,
                    "message": {"id": format!("m{at}"), "model": "claude-haiku-5-5",
                    "usage": {}, "content": [{"type": "text", "text": text}]}})
                .to_string()
            })
            .collect();
        let line = serde_json::json!({"type": "result", "subtype": "success",
            "is_error": false, "result": result, "total_cost_usd": 0.01, "num_turns": 2});
        let reads = crate::review_runs::reads_of(command, "m0");
        fs::write(log, format!("{reads}{}\n{line}\n", calls.join("\n")))
            .map_err(|e| format!("write {}: {e}", log.display()))?;

        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    }
}

/// What is wrong with the outcome `review-run` wrote in `workdir` for a
/// generalist that weighed the finding as it went: a review that does
/// not approve, or keeps no nit at [`PLACE`].
#[must_use]
pub fn whole_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::APPROVE_VERDICT {
        problems.push(format!(
            "a weighing stated before the final answer is not read: the review is {}",
            outcome.verdict
        ));
    }
    let kept = outcome
        .findings
        .iter()
        .any(|f| format!("{}:{}", f.path, f.line) == PLACE && f.severity == review_gate::NIT);
    if !kept {
        problems.push(format!(
            "the nit {GENERALIST} stated at {PLACE} before its final answer is not kept"
        ));
    }

    problems
}

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that weighed another place and said its scope was whole:
/// a review that does not request changes, no blocking finding naming
/// [`PLACE`] as weighed nowhere, or the generalist not named as not
/// reviewed.
#[must_use]
pub fn partial_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "a partial weighing does not request changes: {}",
            outcome.verdict
        ));
    }
    let weighed_no = format!("weighed no finding at {PLACE}");
    let named = outcome.findings.iter().any(|f| {
        f.severity == review_gate::BLOCKING && f.path == "review/" && f.body.contains(&weighed_no)
    });
    if !named {
        problems.push(format!(
            "no blocking finding names {PLACE}, which {GENERALIST} weighed nowhere"
        ));
    }
    let gaps = fs::read_to_string(workdir.join(review_run::gaps::GAPS)).unwrap_or_default();
    let gapped = review_run::gaps::parse(&gaps)
        .unwrap_or_default()
        .iter()
        .any(|g| g.name == GENERALIST && g.reason.contains(&weighed_no));
    if !gapped {
        problems.push(format!(
            "{GENERALIST}, whose weighing is partial, is not named as not reviewed"
        ));
    }

    problems
}

/// What is wrong with the outcome `review-run` wrote in `workdir` for a
/// generalist that stated a blocking finding at [`PLACE`] and then a nit
/// there: a review that does not request changes, or one that no longer
/// holds the blocking finding.
#[must_use]
pub fn standing_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "a blocking finding a later nit at its place follows does not request changes: {}",
            outcome.verdict
        ));
    }
    let stands = outcome
        .findings
        .iter()
        .any(|f| format!("{}:{}", f.path, f.line) == PLACE && f.severity == review_gate::BLOCKING);
    if !stands {
        problems.push(format!(
            "the blocking finding {GENERALIST} stated at {PLACE} is lost to its later nit"
        ));
    }

    problems
}

/// The review outcome `review-run` wrote in `workdir`, when it reads.
pub(crate) fn outcome_in(workdir: &Path) -> Option<review_gate::ReviewOutcome> {
    let text = fs::read_to_string(workdir.join(review_run::OUTCOME)).ok()?;
    review_gate::parse_outcome(&text).ok()
}

/// What is wrong with the review `review-run` wrote in `workdir` for a
/// generalist whose line names [`PLACE`]'s file in a range of
/// [`review_run::outcome::MAX_RANGE`] lines holding it: a review that
/// does not approve, or the generalist named not reviewed, or gaps that
/// do not read, as `review-run` writes them on every review.
#[must_use]
pub fn ranged_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::APPROVE_VERDICT {
        problems.push(format!(
            "a weighing naming {PLACE} in a range of {} lines is not whole: the review is {}",
            review_run::outcome::MAX_RANGE,
            outcome.verdict
        ));
    }
    match gaps_in(workdir) {
        Ok(gaps) if gaps.iter().any(|g| g.name == GENERALIST) => problems.push(format!(
            "{GENERALIST}, whose range of {} lines holds {PLACE}, is named not reviewed",
            review_run::outcome::MAX_RANGE
        )),
        Ok(_) => {}
        Err(e) => problems.push(e),
    }

    problems
}

/// What `review-run` wrote in `workdir` that it did not review.
///
/// # Errors
///
/// Fails when its gaps do not read.
pub(crate) fn gaps_in(workdir: &Path) -> Result<Vec<review_run::gaps::Gap>, String> {
    let path = workdir.join(review_run::gaps::GAPS);
    let text = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    review_run::gaps::parse(&text)
}

/// What is wrong with the prompts `review-run` gave the generalist,
/// `prompts`: none, or one that does not name its specialist's report
/// file or that holds the report's text.
#[must_use]
pub fn files_problems(prompts: &[String]) -> Vec<String> {
    if prompts.is_empty() {
        return vec![format!("{GENERALIST} never ran")];
    }
    let file = format!("`{}`", review_run::plan::report_file(SPECIALIST));
    let mut problems = Vec::new();
    if !prompts.iter().all(|p| p.contains(&file)) {
        problems.push(format!(
            "{GENERALIST} is not told to read {SPECIALIST}'s report from {file}"
        ));
    }
    if prompts.iter().any(|p| p.contains(STATED)) {
        problems.push(format!(
            "{GENERALIST}'s prompt passes on {SPECIALIST}'s report as text"
        ));
    }

    problems
}

/// Runs `review-run` on `workdir`, prepared from `checkout`, with `host`
/// and `extra` after its work directory: why it could not run, or
/// nothing.
pub(crate) fn run_with(
    checkout: &Checkout,
    workdir: &Path,
    host: &WeighingHost,
    extra: &[String],
) -> Result<(), String> {
    prepare(checkout, workdir)?;
    let mut args = vec!["--workdir".to_owned(), workdir.display().to_string()];
    args.extend(extra.iter().cloned());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = review_run::cli::run(host, args, &mut out, &mut err);
    if code != review_run::cli::EXIT_OK {
        let err = String::from_utf8_lossy(&err);
        return Err(format!(
            "review-run exited {code}: {}",
            err.lines().last().unwrap_or_default()
        ));
    }

    Ok(())
}

/// Runs `review-run` on `workdir`, prepared from `checkout`, with a
/// [`WeighingHost`] weighing as `weighs`: the prompts it gave the
/// generalist, or why it could not run.
fn review(
    checkout: &Checkout,
    workdir: &Path,
    weighs: &'static str,
) -> Result<Vec<String>, String> {
    let host = WeighingHost::new(weighs);
    run_with(checkout, workdir, &host, &[])?;

    Ok(host.prompts(GENERALIST))
}

/// What a partial weighing is called where the store must not keep it.
pub const PARTIAL: &str = "partial weighing";

/// What is wrong with an answer store at `store` after the review in
/// `workdir`, whose generalist's answer, `what`, the store must not
/// keep: the specialist's accepted answer not stored, any other answer
/// stored, or a store that cannot be listed. The review ran no agent but
/// the two, and a generalist's answer is stored under a key its
/// specialists' reports are part of, which the run id does not record,
/// so any other answer is the generalist's.
#[must_use]
pub fn stored_problems(workdir: &Path, store: &Path, what: &str) -> Vec<String> {
    let key = match key_in(workdir, SPECIALIST) {
        Ok(key) => key,
        Err(e) => return vec![e],
    };
    let mut problems = Vec::new();
    if !store.join(&key).exists() {
        problems.push(format!(
            "{SPECIALIST}'s accepted answer was not stored as {key}"
        ));
    }
    let entries = match fs::read_dir(store) {
        Ok(entries) => entries,
        Err(e) => {
            problems.push(format!("read {}: {e}", store.display()));
            return problems;
        }
    };
    problems.extend(listed_problems(
        store,
        (&key, what),
        entries.map(|entry| entry.map(|entry| entry.file_name())),
    ));

    problems
}

/// What the listing of the answer store at `store` shows besides the
/// specialist's answer under `key`: each entry that did not read, which
/// could hold the generalist's answer, `what`, then each answer stored
/// under another key, which can only be that answer.
fn listed_problems(
    store: &Path,
    (key, what): (&str, &str),
    names: impl IntoIterator<Item = io::Result<OsString>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut others = Vec::new();
    for name in names {
        match name {
            Ok(name) => {
                let name = name.to_string_lossy().into_owned();
                if review_run::key::is_key(&name) && name != key {
                    others.push(name);
                }
            }
            Err(e) => problems.push(format!("read an entry of {}: {e}", store.display())),
        }
    }
    others.sort();
    problems.extend(
        others
            .into_iter()
            .map(|other| format!("{GENERALIST}'s {what} was stored as {other}")),
    );
    problems
}

/// What is wrong with a review given an answer store a review filled
/// whose generalist answered `what`, which the store must not keep, by
/// the prompts of each of its runs of the specialist and of the
/// generalist: the specialist run again, or the generalist not run
/// again.
#[must_use]
pub fn reused_problems(specialist: &[String], generalist: &[String], what: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !specialist.is_empty() {
        problems.push(format!(
            "a review given the store ran {SPECIALIST} again, whose answer it holds"
        ));
    }
    if generalist.is_empty() {
        problems.push(format!(
            "a review given the store took {GENERALIST}'s {what} from it"
        ));
    }

    problems
}

/// Runs two reviews under `workdir`, prepared from `checkout`, with one
/// answer store, each with a generalist that weighs another place than
/// the specialist's finding, and returns what is wrong with what the
/// store kept and what the second review ran.
#[must_use]
pub fn review_run_keeps_no_partial_weighing(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    let store = workdir.join("answers");
    let extra = [
        "--head-sha".to_owned(),
        crate::review_resume::HEAD.to_owned(),
        format!("--answers={}", store.display()),
    ];
    let first = workdir.join("stored");
    if let Err(e) = run_with(checkout, &first, &WeighingHost::new(ELSEWHERE), &extra) {
        return vec![e];
    }
    let mut problems = stored_problems(&first, &store, PARTIAL);
    let host = WeighingHost::new(ELSEWHERE);
    match run_with(checkout, &workdir.join("again"), &host, &extra) {
        Ok(()) => problems.extend(reused_problems(
            &host.prompts(SPECIALIST),
            &host.prompts(GENERALIST),
            PARTIAL,
        )),
        Err(e) => problems.push(e),
    }

    problems
}

/// What is wrong with how `review-run`, on a work directory `workdir`
/// prepared from `checkout`, tells its generalist where its
/// specialist's report is: not from its file, or by passing on its
/// text.
#[must_use]
pub fn review_run_points_to_report_files(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    match review(checkout, workdir, WHOLE) {
        Ok(prompts) => files_problems(&prompts),
        Err(e) => vec![e],
    }
}

/// What is wrong with how `review-run`, on work directories under
/// `workdir` prepared from `checkout`, reads a weighing stated as it
/// went, at the place or spelled in the pull request's tree, decides a
/// partial one, a range too wide to cover the place included, takes a
/// range of [`review_run::outcome::MAX_RANGE`] lines holding the place
/// as weighing it, and keeps a blocking finding beside a later nit at
/// its place.
#[must_use]
pub fn review_run_reads_whole_weighings(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    let whole = workdir.join("whole");
    let in_tree = workdir.join("in-tree");
    let partial = workdir.join("partial");
    let wide = workdir.join("wide");
    let standing = workdir.join("standing");
    let ranged = workdir.join("ranged");
    let past_range = workdir.join("past-range");
    let ran = review(checkout, &whole, WHOLE).and_then(|_| {
        review(checkout, &in_tree, IN_TREE)?;
        review(checkout, &partial, ELSEWHERE)?;
        review(checkout, &wide, WIDE)?;
        review(checkout, &standing, STANDING)?;
        review(checkout, &ranged, RANGED)?;
        review(checkout, &past_range, PAST_RANGE)
    });
    match ran {
        Ok(_) => {
            let mut problems = whole_problems(&whole);
            problems.extend(
                whole_problems(&in_tree)
                    .into_iter()
                    .map(|p| format!("a weighing spelled in the pull request's tree: {p}")),
            );
            problems.extend(partial_problems(&partial));
            problems.extend(
                partial_problems(&wide)
                    .into_iter()
                    .map(|p| format!("a weighing naming its file in a range too wide: {p}")),
            );
            problems.extend(standing_problems(&standing));
            problems.extend(ranged_problems(&ranged));
            problems.extend(
                partial_problems(&past_range)
                    .into_iter()
                    .map(|p| format!("a weighing naming its file in a range a line too long: {p}")),
            );
            problems
        }
        Err(e) => vec![e],
    }
}

#[cfg(test)]
mod tests;
