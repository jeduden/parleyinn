//! ENG-40: how the review assembles a specialist's report from the
//! finding, revision and withdrawal lines of its run log, in order. A
//! revision replaces the finding stated at its place and a withdrawal
//! removes it; a revision of a place where nothing was stated stands as
//! the finding it states, and a withdrawal of one removes nothing and
//! leaves a note naming its place and reason, which is set aside, listed
//! in `review/ignored.json` and counted. A revision that moves a
//! finding to another place is in no form, so the report keeps it at
//! its new place in no form for its generalist to weigh, the finding
//! standing at its old: a finding moves by its withdrawal and a new
//! finding line. The report ends with the outcome the specialist
//! answered, or with one derived from its lines when it answered none
//! or one its lines contradict. Of the lines that do not read and name
//! no file and line, the first ten are each a blocking finding quoting
//! it, and the rest are counted together in one more, the report's
//! other findings kept. The check runs `review-run` once per [`Shape`] on a work
//! directory with a stand-in for the `claude` command line whose
//! specialist reads its whole diff and states the shape's lines, and
//! whose generalist weighs every place they name.

use std::fs;
use std::path::Path;

use review_eval::host::{Command, Host, Output};

use crate::Checkout;
use crate::review_refusals::{GENERALIST, SPECIALIST, prepare};
use crate::review_runs::{agent_of, reads_of};

/// The finding the specialist states first.
pub const FIRST: &str = "src/a.rs:1 — if not addressed: a hook panics — I9";
/// [`FIRST`] revised at its place.
pub const REVISION: &str = "src/a.rs:1 — if not addressed: a hook panics on a long line — I9";
/// A finding at a place where the specialist stated nothing.
pub const ELSEWHERE: &str = "src/b.rs:2 — if not addressed: a name misleads — I6";
/// The reason each withdrawal gives.
pub const REASON: &str = "the hook is never reached";
/// A revision that moves [`FIRST`] to another place.
pub const MOVED: &str = "revised: src/a.rs:1 → src/a.rs:5 — if not addressed: a hook panics — I9";
/// The outcome line the specialist answers when its lines hold a
/// finding.
pub const FINDINGS: &str = "outcome: findings — one finding.";
/// The outcome line it answers when they hold none.
pub const NONE: &str = "outcome: none — nothing found.";
/// The outcome `review-run` derives for a report that holds one
/// finding.
pub const DERIVED: &str = "outcome: findings — 1 finding stated in the run log";
/// How many lines that do not read the specialist states past
/// [`review_run::outcome::MOST_UNREADABLE`].
pub const PAST: usize = 2;

/// What the specialist states in its run log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// [`FIRST`], then its revision, [`REVISION`].
    Revised,
    /// [`FIRST`], then its withdrawal, and answers [`NONE`].
    Withdrawn,
    /// A revision of a place where nothing was stated, [`ELSEWHERE`].
    RevisedNothing,
    /// [`FIRST`], then a withdrawal at a place where nothing was stated.
    WithdrewNothing,
    /// [`FIRST`], then [`MOVED`], a revision that moves it.
    Moved,
    /// [`FIRST`], and answers no outcome line.
    Unanswered,
    /// [`FIRST`], and answers [`NONE`], which its line contradicts.
    Contradicted,
    /// [`FIRST`], then more lines naming no file and line than the review names one
    /// by one.
    PastTenth,
}

impl Shape {
    /// Every shape, in the order the check runs them.
    pub const ALL: [Self; 8] = [
        Self::Revised,
        Self::Withdrawn,
        Self::RevisedNothing,
        Self::WithdrewNothing,
        Self::Moved,
        Self::Unanswered,
        Self::Contradicted,
        Self::PastTenth,
    ];

    /// Its name, for its work directory and its problems.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Revised => "revised",
            Self::Withdrawn => "withdrawn",
            Self::RevisedNothing => "revised-nothing",
            Self::WithdrewNothing => "withdrew-nothing",
            Self::Moved => "moved",
            Self::Unanswered => "unanswered",
            Self::Contradicted => "contradicted",
            Self::PastTenth => "past-tenth",
        }
    }

    /// The lines the specialist states, in order.
    #[must_use]
    pub fn states(self) -> String {
        match self {
            Self::Revised => format!("{FIRST}\nrevised: {REVISION}"),
            Self::Withdrawn => format!("{FIRST}\nwithdrawn: src/a.rs:1 — {REASON}"),
            Self::RevisedNothing => format!("revised: {ELSEWHERE}"),
            Self::WithdrewNothing => format!("{FIRST}\nwithdrawn: src/b.rs:2 — {REASON}"),
            Self::Moved => format!("{FIRST}\n{MOVED}"),
            Self::Unanswered | Self::Contradicted => FIRST.to_owned(),
            Self::PastTenth => std::iter::once(FIRST.to_owned())
                .chain((1..=unreadable_lines()).map(placeless))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    /// The specialist's final answer.
    #[must_use]
    pub fn answers(self) -> &'static str {
        match self {
            Self::Withdrawn | Self::Contradicted => NONE,
            Self::Unanswered => "I read the diff and stated what I found.",
            _ => FINDINGS,
        }
    }

    /// The report `review-run` must assemble from what the specialist
    /// stated.
    #[must_use]
    pub fn report(self) -> String {
        match self {
            Self::Revised => format!("{REVISION}\n{FINDINGS}\n"),
            Self::Withdrawn => format!("{NONE}\n"),
            Self::RevisedNothing => format!("{ELSEWHERE}\n{FINDINGS}\n"),
            Self::WithdrewNothing | Self::PastTenth => format!("{FIRST}\n{FINDINGS}\n"),
            Self::Moved => format!("{FIRST}\n{}\n{FINDINGS}\n", moved_kept()),
            Self::Unanswered | Self::Contradicted => format!("{FIRST}\n{DERIVED}\n"),
        }
    }
}

/// How many lines naming no file and line the [`Shape::PastTenth`]
/// specialist states.
#[must_use]
pub fn unreadable_lines() -> usize {
    review_run::outcome::MOST_UNREADABLE + PAST
}

/// The note the [`Shape::WithdrewNothing`] specialist's withdrawal
/// leaves.
#[must_use]
pub fn withdrew_nothing() -> String {
    format!(
        "{} src/b.rs:2 — {REASON}",
        review_gate::report::WITHDREW_NOTHING
    )
}

/// What the review's summary says of one line set aside as no finding.
pub const SET_ASIDE: &str = "Set aside as no finding: 1 line";

/// The `n`th line the [`Shape::PastTenth`] specialist states, in no
/// form at the forms' template place, so it names no file and line.
#[must_use]
pub fn placeless(n: usize) -> String {
    format!("path:line — if not addressed: form {n} is copied — I9")
}

/// [`MOVED`] as the report keeps it, at its new place in no form.
#[must_use]
pub fn moved_kept() -> String {
    review_gate::report::no_form("src/a.rs", 5, MOVED)
}

/// A stand-in for the `claude` command line: the specialist reads its
/// whole diff, states what `shape` says and answers its final answer;
/// the generalist weighs a nit at each place the shapes name and closes
/// with a sentence.
#[derive(Debug)]
pub struct AssemblyHost {
    pub shape: Shape,
}

impl Host for AssemblyHost {
    fn run(&self, command: &Command) -> Result<Output, String> {
        if let Some(out) = crate::review_runs::version(command) {
            return Ok(out);
        }
        let (text, result) = if agent_of(command) == GENERALIST {
            let answer = format!(
                "src/a.rs:1 — nit — a hook panics — {SPECIALIST}\n\
                 src/a.rs:5 — nit — a hook panics — {SPECIALIST}\n\
                 src/b.rs:2 — nit — a name misleads — {SPECIALIST}\n\
                 {GENERALIST} weighed its whole scope."
            );
            (answer.clone(), answer)
        } else {
            (self.shape.states(), self.shape.answers().to_owned())
        };
        let log = command
            .stdout_to
            .as_deref()
            .ok_or("the run logs to no file")?;
        let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null,
            "message": {"id": "m", "model": "claude-haiku-5-5", "usage": {},
            "content": [{"type": "text", "text": text}]}});
        let line = serde_json::json!({"type": "result", "subtype": "success",
            "is_error": false, "result": result, "total_cost_usd": 0.01, "num_turns": 2});
        fs::write(log, format!("{}{call}\n{line}\n", reads_of(command, "m")))
            .map_err(|e| format!("write {}: {e}", log.display()))?;

        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    }
}

/// What `review-run` wrote in a work directory: the specialist's
/// report, the bodies of the blocking findings of the review outcome at
/// that report, the outcome's summary, and the lines set aside as no
/// finding.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Assembled {
    pub report: String,
    pub blocking: Vec<String>,
    pub summary: String,
    pub ignored: String,
}

impl Assembled {
    /// What `review-run` wrote in `workdir`, nothing for a file that
    /// does not read.
    #[must_use]
    pub fn read(workdir: &Path) -> Self {
        let file = review_run::plan::report_file(SPECIALIST);
        let read = |rel: &str| fs::read_to_string(workdir.join(rel)).unwrap_or_default();
        let (blocking, summary) = review_gate::parse_outcome(&read(review_run::OUTCOME))
            .map(|o| {
                let blocking = o
                    .findings
                    .into_iter()
                    .filter(|f| f.severity == review_gate::BLOCKING && f.path == file)
                    .map(|f| f.body)
                    .collect();
                (blocking, o.summary)
            })
            .unwrap_or_default();
        Self {
            report: read(&file),
            blocking,
            summary,
            ignored: read(review_run::reading::IGNORED),
        }
    }

    /// Whether a blocking finding quotes `line`.
    fn quotes(&self, line: &str) -> bool {
        let quoted = format!("`{line}`");
        self.blocking.iter().any(|b| b.contains(&quoted))
    }
}

/// What is wrong with what `review-run` assembled for a specialist that
/// stated `shape`'s lines: a report other than [`Shape::report`]; for
/// [`Shape::WithdrewNothing`], its note not listed in
/// `review/ignored.json` or not counted in the summary; for
/// [`Shape::Moved`], a blocking finding quoting [`MOVED`], which the
/// report keeps at its new place; and for
/// [`Shape::PastTenth`], a line of the first ten not quoted in its own
/// blocking finding, one past them quoted, or the rest not counted in
/// one more.
#[must_use]
pub fn shape_problems(shape: Shape, wrote: &Assembled) -> Vec<String> {
    let mut problems = Vec::new();
    let want = shape.report();
    if wrote.report != want {
        problems.push(format!(
            "{}: the report is {:?}, not {want:?}",
            shape.name(),
            wrote.report
        ));
    }
    if shape == Shape::WithdrewNothing {
        let note = withdrew_nothing();
        if !wrote.ignored.contains(&note) {
            problems.push(format!(
                "withdrew-nothing: the note {note:?} is not listed in review/ignored.json"
            ));
        }
        if !wrote.summary.contains(SET_ASIDE) {
            problems.push(format!(
                "withdrew-nothing: the note is not counted in the summary: {:?}",
                wrote.summary
            ));
        }
    }
    if shape == Shape::Moved && wrote.quotes(MOVED) {
        problems.push(format!(
            "moved: a revision that moves a finding is a blocking finding quoting it, not \
             kept at its new place: {:?}",
            wrote.blocking
        ));
    }
    if shape == Shape::PastTenth {
        problems.extend(past_tenth_problems(wrote));
    }

    problems
}

/// What is wrong with the blocking findings `review-run` wrote for a
/// specialist that stated more lines naming no file and line than the
/// review names one by one.
fn past_tenth_problems(wrote: &Assembled) -> Vec<String> {
    let most = review_run::outcome::MOST_UNREADABLE;
    let mut problems: Vec<String> = (1..=most)
        .map(placeless)
        .filter(|line| !wrote.quotes(line))
        .map(|line| format!("past-tenth: `{line}`, of the first {most}, is not quoted"))
        .collect();
    problems.extend(
        (most + 1..=unreadable_lines())
            .map(placeless)
            .filter(|line| wrote.quotes(line))
            .map(|line| format!("past-tenth: `{line}`, past the first {most}, is quoted")),
    );
    let counted = format!("{SPECIALIST} and {PAST} more lines that do not read");
    if !wrote.blocking.contains(&counted) {
        problems.push(format!(
            "past-tenth: the lines past the first {most} are not counted together: {:?}",
            wrote.blocking
        ));
    }

    problems
}

/// Runs `review-run` once per [`Shape`] on a work directory under
/// `workdir` prepared from `checkout`, and returns what is wrong with
/// each report it assembled.
#[must_use]
pub fn review_run_assembles_reports(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for shape in Shape::ALL {
        let dir = workdir.join(shape.name());
        match assemble(checkout, &dir, shape) {
            Ok(()) => problems.extend(shape_problems(shape, &Assembled::read(&dir))),
            Err(e) => problems.push(format!("{}: {e}", shape.name())),
        }
    }

    problems
}

/// Runs `review-run` on `workdir`, prepared from `checkout`, with an
/// [`AssemblyHost`] stating `shape`'s lines: why it could not run, or
/// nothing.
fn assemble(checkout: &Checkout, workdir: &Path, shape: Shape) -> Result<(), String> {
    prepare(checkout, workdir)?;
    // A report holding a line that names no file and line is refused,
    // which would trip the breaker over its one specialist: this
    // review's never trips.
    let args = [
        "--workdir".to_owned(),
        workdir.display().to_string(),
        "--breaker-fraction=1".to_owned(),
    ];
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = review_run::cli::run(&AssemblyHost { shape }, args, &mut out, &mut err);
    if code != review_run::cli::EXIT_OK {
        let err = String::from_utf8_lossy(&err);
        return Err(format!(
            "review-run exited {code}: {}",
            err.lines().last().unwrap_or_default()
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests;
