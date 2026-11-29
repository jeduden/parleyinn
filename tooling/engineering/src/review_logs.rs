//! ENG-39 and ENG-40, with ENG-38's list of what the review did not
//! review: the review reads every specialist's run log,
//! whatever result the run ended with, and decides from the log alone
//! what it covered. The check runs `review-run` once per [`Mode`] on a
//! work directory whose one specialist has a diff of [`DIFF_LINES`]
//! lines, with a stand-in for the `claude` command line whose
//! specialist reads its diff with `Read` calls as the real command line
//! logs them, and whose generalist keeps the specialist's finding as a
//! nit; then the gate on what `review-run` wrote. How a run ended is
//! ENG-39's, [`Mode::ENDINGS`]: a specialist cut off at its turn budget
//! or killed at its deadline after its reads covered its whole diff
//! must be consulted, its finding its report, and the review decided
//! with no gap, though the killed run's log ends with no result; one
//! cut off before it
//! stated any line or an outcome must be a `partial:` gap saying so, its
//! report no clean pass, so the review requests changes; and one whose
//! log holds no model call did not run, so it is run once more, as it
//! cost nothing, and the gate posts nothing. How its log is read is
//! ENG-40's, [`Mode::READING`]: one that read part of its diff must be a
//! `partial:` gap naming the lines it did not read, so the review
//! requests changes and the gate posts that request; a line that says it
//! is no finding must be set aside and listed in `review/ignored.json`,
//! the finding beside it kept; a finding off its form must be read as
//! the finding it states, its slip listed there and counted, and block
//! nothing; and a finding-shaped line that does not read and names no
//! file and line must be its own blocking finding quoting it, the
//! finding beside it kept. What the review lists beside its outcome is
//! ENG-38's, [`Mode::LISTED`]: the specialist that read part of its
//! diff and the one that stated such a line must each be a gap, the
//! first naming the lines it did not read and the second quoting the
//! line, and each named not reviewed in `review/not-reviewed.md`.

use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use review_eval::host::{Command, Host, Output};

use crate::Checkout;
use crate::review_refusals::{GENERALIST, SPECIALIST, gate};
use crate::review_runs::{FINDING, agent_of, diff_of, read_lines, version};

/// The lines of the specialist's diff.
pub const DIFF_LINES: usize = 30;
/// The lines each of the stand-in's reads takes.
pub const READ: usize = 20;
/// The lines the specialist reads when it reads only part of its diff.
pub const PART: usize = 10;
/// A line saying all is well at a place, which is no finding.
pub const ALL_WELL: &str = "src/b.rs:2 — no finding";
/// The specialist's finding off its form: its sentence ends with its
/// id, and no dash stands before it.
pub const OFF_FORM: &str = "src/a.rs:1 — if not addressed: a long line hides a bug, breaking I9.";
/// A finding-shaped line in no form at the forms' template place, so it
/// names no file and line.
pub const MALFORMED: &str = "path:line — if not addressed: a copied form — I9";

/// How the stand-in specialist runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// It reads its whole diff, states its finding and is cut off at its
    /// turn budget before its answer.
    Cut,
    /// It reads its whole diff and is cut off at its turn budget before
    /// it states any line or an outcome.
    CutSilent,
    /// It reads its whole diff, states its finding and is killed at its
    /// deadline before its answer, its log ending with no result.
    Deadline,
    /// It reads only its diff's first [`PART`] lines, states its finding
    /// and answers.
    Partial,
    /// It reads its whole diff, states its finding and [`ALL_WELL`], and
    /// answers.
    AllWell,
    /// It reads its whole diff, states [`OFF_FORM`], its finding off its
    /// form, and answers.
    OffForm,
    /// It reads its whole diff, states its finding and [`MALFORMED`],
    /// and answers.
    Malformed,
    /// It ends before any model call.
    Silent,
}

impl Mode {
    /// Every mode, in the order the check runs them.
    pub const ALL: [Self; 8] = [
        Self::Cut,
        Self::CutSilent,
        Self::Deadline,
        Self::Partial,
        Self::AllWell,
        Self::OffForm,
        Self::Malformed,
        Self::Silent,
    ];

    /// How a run ended (ENG-39): cut off at its turn budget after it
    /// read its whole diff, cut off there before it stated anything,
    /// killed at its deadline after it read its whole diff, and ended
    /// before any model call.
    pub const ENDINGS: [Self; 4] = [Self::Cut, Self::CutSilent, Self::Deadline, Self::Silent];

    /// How a run's log is read (ENG-40): part of its diff read, a line
    /// that is no finding, a finding off its form and a line in no form
    /// naming no file and line.
    pub const READING: [Self; 4] = [Self::Partial, Self::AllWell, Self::OffForm, Self::Malformed];

    /// What the review lists beside its outcome as not reviewed
    /// (ENG-38): part of its diff read, and a line that does not read.
    pub const LISTED: [Self; 2] = [Self::Partial, Self::Malformed];

    /// Its name, for its work directory and its problems.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::CutSilent => "cut-silent",
            Self::Deadline => "deadline",
            Self::Partial => "partial",
            Self::AllWell => "all-well",
            Self::OffForm => "off-form",
            Self::Malformed => "malformed",
            Self::Silent => "silent",
        }
    }
}

/// A stand-in for the `claude` command line: the specialist runs as
/// `mode` says, each of its runs counted; the generalist keeps its
/// finding as a nit and closes with a sentence.
#[derive(Debug)]
pub struct LogHost {
    pub mode: Mode,
    runs: Mutex<usize>,
}

impl LogHost {
    /// A stand-in whose specialist runs as `mode` says.
    #[must_use]
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            runs: Mutex::new(0),
        }
    }

    /// How many times the specialist ran.
    #[must_use]
    pub fn runs(&self) -> usize {
        *self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Host for LogHost {
    fn run(&self, command: &Command) -> Result<Output, String> {
        if let Some(out) = version(command) {
            return Ok(out);
        }
        let text = if agent_of(command) == GENERALIST {
            let answer = format!("src/a.rs:1 — nit — a long line — {SPECIALIST}\nSound.");
            let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null,
                "message": {"id": "g", "model": "claude-opus-5-5", "usage": {},
                "content": [{"type": "text", "text": answer}]}});
            let result = serde_json::json!({"type": "result", "subtype": "success",
                "is_error": false, "result": answer, "total_cost_usd": 0.05, "num_turns": 2});
            format!("{call}\n{result}\n")
        } else {
            *self.runs.lock().unwrap_or_else(PoisonError::into_inner) += 1;
            specialist_log(command, self.mode)
        };
        let log = command
            .stdout_to
            .as_deref()
            .ok_or("the run logs to no file")?;
        fs::write(log, text).map_err(|e| format!("write {}: {e}", log.display()))?;
        if self.mode == Mode::Deadline && agent_of(command) == SPECIALIST {
            return Ok(Output {
                code: None,
                timed_out: true,
                ..Output::default()
            });
        }

        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    }
}

/// The log of the specialist's run of `command` as `mode` says: its
/// reads of its diff, the lines it stated, and its result.
#[must_use]
pub fn specialist_log(command: &Command, mode: Mode) -> String {
    if mode == Mode::Silent {
        return "{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\
                \"result\":\"\",\"total_cost_usd\":0,\"num_turns\":1}\n"
            .to_owned();
    }
    let path = command
        .cwd
        .join(diff_of(command).unwrap_or_default())
        .display()
        .to_string();
    let reads = if mode == Mode::Partial {
        read_lines("m", &path, (1, PART))
    } else {
        read_lines("m", &path, (1, READ)) + &read_lines("m", &path, (READ + 1, READ))
    };
    let stated = match mode {
        Mode::AllWell => format!("{FINDING}\n{ALL_WELL}"),
        Mode::OffForm => OFF_FORM.to_owned(),
        Mode::Malformed => format!("{FINDING}\n{MALFORMED}"),
        Mode::CutSilent => "I read the diff; now the context.".to_owned(),
        _ => FINDING.to_owned(),
    };
    // A run killed at its deadline has no result to report its cost:
    // the call that stated its finding, apart from its reads, used
    // tokens, as the command line logs every model call.
    let id = if mode == Mode::Deadline {
        "m-stated"
    } else {
        "m"
    };
    let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": id, "model": "claude-haiku-5-5",
        "usage": {"input_tokens": 10, "output_tokens": 5},
        "content": [{"type": "text", "text": stated}]}});
    if mode == Mode::Deadline {
        return format!("{reads}{call}\n");
    }
    let result = if matches!(mode, Mode::Cut | Mode::CutSilent) {
        serde_json::json!({"type": "result", "subtype": "error_max_turns", "is_error": true,
            "result": "", "total_cost_usd": 0.05, "num_turns": 20})
    } else {
        serde_json::json!({"type": "result", "subtype": "success", "is_error": false,
            "result": "outcome: findings — one finding.", "total_cost_usd": 0.01,
            "num_turns": 4})
    };

    format!("{reads}{call}\n{result}\n")
}

/// Lays out in `workdir` what the review job prepares for `review-run`,
/// as [`crate::review_refusals::prepare`] does, and the specialist's
/// diff of [`DIFF_LINES`] lines.
///
/// # Errors
///
/// Fails naming the file that cannot be read or written.
pub fn prepare(checkout: &Checkout, workdir: &Path) -> Result<(), String> {
    crate::review_refusals::prepare(checkout, workdir)?;
    let diffs = workdir.join("review/diffs");
    let diff = "+let x = 1;\n".repeat(DIFF_LINES);
    fs::create_dir_all(&diffs)
        .and_then(|()| fs::write(diffs.join(format!("{SPECIALIST}.diff")), diff))
        .map_err(|e| format!("write {}: {e}", diffs.display()))
}

/// What `review-run` wrote in a work directory, read.
#[derive(Debug)]
pub struct Wrote {
    /// The specialist's report.
    pub report: String,
    /// The review outcome.
    pub outcome: Option<review_gate::ReviewOutcome>,
    /// The agents consulted.
    pub consulted: String,
    /// What was not reviewed whole.
    pub gaps: Vec<review_run::gaps::Gap>,
    /// What was not reviewed whole, for a person.
    pub not_reviewed: String,
    /// The lines set aside as no finding, and the notes of the findings
    /// read off their form.
    pub ignored: String,
    /// What the gate posts, or why it posts nothing.
    pub gate: Result<String, String>,
}

impl Default for Wrote {
    /// Nothing written, and a gate that posts nothing.
    fn default() -> Self {
        Self {
            report: String::new(),
            outcome: None,
            consulted: String::new(),
            gaps: Vec::new(),
            not_reviewed: String::new(),
            ignored: String::new(),
            gate: Err(String::new()),
        }
    }
}

impl Wrote {
    /// What `review-run` wrote in `workdir`, and what the gate posts
    /// from it.
    #[must_use]
    pub fn read(workdir: &Path) -> Self {
        let read = |rel: &str| fs::read_to_string(workdir.join(rel)).unwrap_or_default();
        Self {
            report: read(&review_run::plan::report_file(SPECIALIST)),
            outcome: review_gate::parse_outcome(&read(review_run::OUTCOME)).ok(),
            consulted: read(review_run::CONSULTED),
            gaps: review_run::gaps::parse(&read(review_run::gaps::GAPS)).unwrap_or_default(),
            not_reviewed: read(review_run::gaps::NOT_REVIEWED),
            ignored: read(review_run::reading::IGNORED),
            gate: gate(workdir).map(|review| review.event),
        }
    }

    /// Whether the outcome holds a blocking finding at `path` whose body
    /// holds `words`.
    fn blocks(&self, path: &str, words: &str) -> bool {
        self.outcome.as_ref().is_some_and(|o| {
            o.findings.iter().any(|f| {
                f.severity == review_gate::BLOCKING && f.path == path && f.body.contains(words)
            })
        })
    }

    /// The outcome's verdict, or nothing when it does not read.
    fn verdict(&self) -> &str {
        self.outcome.as_ref().map_or("", |o| o.verdict.as_str())
    }

    /// The gap named for the specialist, when there is one.
    fn gap(&self) -> Option<&str> {
        self.gaps
            .iter()
            .find(|g| g.name == SPECIALIST)
            .map(|g| g.reason.as_str())
    }
}

/// The report the specialist's finding gives, ended with the outcome
/// `review-run` derives for it or takes from its answer.
fn report_of(outcome: &str) -> String {
    format!("{FINDING}\n{outcome}\n")
}

/// The outcome line the specialist answers.
const ANSWERED: &str = "outcome: findings — one finding.";

/// What is wrong with what `review-run` and the gate made of a run of
/// the specialist as `mode` says, `wrote` what they wrote and `runs`
/// how many times it ran.
#[must_use]
pub fn mode_problems(mode: Mode, wrote: &Wrote, runs: usize) -> Vec<String> {
    let consulted = wrote.consulted.contains(&format!("\"{SPECIALIST}\""));
    let wants = match mode {
        Mode::Cut | Mode::Deadline => cut_wants(wrote, consulted, runs),
        Mode::CutSilent => cut_silent_wants(wrote, consulted, runs),
        Mode::Partial => partial_wants(wrote, consulted),
        Mode::AllWell => vec![
            (
                wrote.report == report_of(ANSWERED),
                "the finding beside a line saying all is well is not kept",
            ),
            (
                wrote.ignored.contains(ALL_WELL),
                "a line saying all is well is not listed in review/ignored.json",
            ),
            (
                wrote.verdict() == review_gate::APPROVE_VERDICT,
                "a line set aside as no finding blocks the review",
            ),
        ],
        Mode::OffForm => off_form_wants(wrote),
        Mode::Malformed => vec![
            (
                wrote.report == report_of(ANSWERED),
                "the finding beside a line naming no file and line is not kept",
            ),
            (
                wrote.blocks(
                    &review_run::plan::report_file(SPECIALIST),
                    &format!("`{MALFORMED}`"),
                ),
                "a line naming no file and line is not its own blocking finding quoting it",
            ),
            (
                wrote.gate.as_deref() == Ok(review_gate::REQUEST_CHANGES),
                "the gate does not post the request for changes a line naming no file and line makes",
            ),
        ],
        Mode::Silent => silent_wants(wrote, consulted, runs),
    };

    wants
        .into_iter()
        .filter(|(holds, _)| !holds)
        .map(|(_, what)| format!("{}: {what}", mode.name()))
        .collect()
}

/// What a specialist that stated its finding off its form must give.
fn off_form_wants(wrote: &Wrote) -> Vec<(bool, &'static str)> {
    let counted = wrote.outcome.as_ref().is_some_and(|o| {
        o.summary
            .contains(" Read off its form, as the finding it states: 1 line")
    });
    vec![
        (
            wrote.report == format!("{OFF_FORM} — I9\n{ANSWERED}\n"),
            "a finding off its form is not kept as the finding it states",
        ),
        (
            wrote.ignored.contains(OFF_FORM),
            "a finding read off its form is not listed in review/ignored.json",
        ),
        (
            counted,
            "a finding read off its form is not counted in the review's summary",
        ),
        (
            wrote.verdict() == review_gate::APPROVE_VERDICT
                && wrote.gate.as_deref() == Ok(review_gate::APPROVE),
            "a finding read off its form blocks the review",
        ),
    ]
}

/// What a specialist cut off after reading its whole diff must give,
/// each with what is wrong when it does not hold.
fn cut_wants(wrote: &Wrote, consulted: bool, runs: usize) -> Vec<(bool, &'static str)> {
    vec![
        (
            consulted,
            "a specialist cut off after reading its whole diff is not consulted",
        ),
        (
            wrote.gap().is_none(),
            "a specialist that read its whole diff is named not reviewed",
        ),
        (
            wrote.report == report_of("outcome: findings — 1 finding stated in the run log"),
            "the finding the specialist stated before it was cut off is not its report",
        ),
        (
            wrote.verdict() == review_gate::APPROVE_VERDICT
                && wrote.gate.as_deref() == Ok(review_gate::APPROVE),
            "a review whose cut specialist read its whole diff is not decided as any other",
        ),
        (
            runs == 1,
            "a specialist cut off after it was charged is run again",
        ),
    ]
}

/// What a specialist cut off before it stated any line or an outcome
/// must give: no clean pass.
fn cut_silent_wants(wrote: &Wrote, consulted: bool, runs: usize) -> Vec<(bool, &'static str)> {
    let why = "partial: it ended without a successful result (its run ended with \
               error_max_turns) before it stated any line or an outcome";
    vec![
        (
            consulted,
            "a specialist cut off before it stated anything is not consulted",
        ),
        (
            wrote.gap() == Some(why),
            "a specialist cut off before it stated anything is not named partial",
        ),
        (
            wrote.blocks("review/", "before it stated any line or an outcome"),
            "a specialist cut off before it stated anything is not named in a blocking finding",
        ),
        (
            wrote.report == format!("{}\n", review_gate::report::CUT_BEFORE_STATING),
            "the report of a specialist cut off before it stated anything reads as a clean pass",
        ),
        (
            wrote.gate.as_deref() == Ok(review_gate::REQUEST_CHANGES),
            "the gate does not post the request for changes a specialist cut off before it \
             stated anything makes",
        ),
        (
            runs == 1,
            "a specialist cut off after it was charged is run again",
        ),
    ]
}

/// Why the review lists the specialist that read part of its diff:
/// the lines it did not read.
fn partial_reason() -> String {
    format!(
        "partial: its log shows no Read of lines {}-{DIFF_LINES} of \
         review/diffs/{SPECIALIST}.diff, of {DIFF_LINES} lines",
        PART + 1
    )
}

/// What a specialist that read part of its diff must give.
fn partial_wants(wrote: &Wrote, consulted: bool) -> Vec<(bool, &'static str)> {
    let why = partial_reason();
    vec![
        (
            consulted,
            "a specialist that read part of its diff is not consulted",
        ),
        (
            wrote.gap() == Some(why.as_str()),
            "the lines a specialist did not read are not its gap",
        ),
        (
            wrote.blocks("review/", "did not read its whole diff"),
            "the lines a specialist did not read are not named in a blocking finding",
        ),
        (
            wrote.gate.as_deref() == Ok(review_gate::REQUEST_CHANGES),
            "the gate does not post the request for changes a partial specialist makes",
        ),
    ]
}

/// What a specialist whose log holds no model call must give.
fn silent_wants(wrote: &Wrote, consulted: bool, runs: usize) -> Vec<(bool, &'static str)> {
    let unconsulted = format!("dispatched but not consulted: {SPECIALIST}");
    vec![
        (
            !consulted,
            "a specialist whose log holds no model call is consulted",
        ),
        (
            runs == 2,
            "a specialist that did not run and cost nothing is not run once more",
        ),
        (
            wrote.blocks("review/", &format!("{SPECIALIST} did not run")),
            "a specialist that did not run is not named in a blocking finding",
        ),
        (
            wrote.gate.as_ref().is_err_and(|e| e.contains(&unconsulted)),
            "the gate posts a review a dispatched specialist did not run in",
        ),
    ]
}

/// What is wrong with the list `review-run` wrote beside the review
/// outcome (ENG-38) for a run of the specialist as `mode` says, `wrote`
/// what it wrote: one that read part of its diff must be listed with
/// the lines it did not read, and one that stated a line that does not
/// read listed unreadable, quoting it, each named not reviewed in the
/// file for a person; the other modes list nothing here.
#[must_use]
pub fn listed_problems(mode: Mode, wrote: &Wrote) -> Vec<String> {
    let named = |reason: &dyn Fn(&str) -> bool| {
        let item = format!("- `{SPECIALIST}` (specialist): ");
        wrote
            .not_reviewed
            .lines()
            .any(|l| l.strip_prefix(item.as_str()).is_some_and(reason))
    };
    let wants = match mode {
        Mode::Partial => {
            let why = partial_reason();
            let is = |r: &str| r == why;
            vec![
                (
                    wrote.gap().is_some_and(is),
                    "a specialist that read part of its diff is not listed beside the review \
                     outcome, naming the lines it did not read",
                ),
                (
                    named(&is),
                    "a specialist that read part of its diff is not named not reviewed",
                ),
            ]
        }
        Mode::Malformed => {
            let quoted = format!("`{MALFORMED}`");
            let is = |r: &str| r.starts_with(review_run::gaps::UNREADABLE) && r.ends_with(&quoted);
            vec![
                (
                    wrote.gap().is_some_and(is),
                    "a specialist that stated a line that does not read is not listed beside \
                     the review outcome, quoting it",
                ),
                (
                    named(&is),
                    "a specialist that stated a line that does not read is not named not \
                     reviewed",
                ),
            ]
        }
        _ => Vec::new(),
    };

    wants
        .into_iter()
        .filter(|(holds, _)| !holds)
        .map(|(_, what)| format!("{}: {what}", mode.name()))
        .collect()
}

/// Runs `review-run` on a work directory under `workdir`, prepared
/// from `checkout`, once per [`Mode`], and returns what is wrong with
/// what it and the gate made of each.
#[must_use]
pub fn review_run_reads_every_log(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    review_run_reads_logs(checkout, workdir, &Mode::ALL)
}

/// Runs `review-run` on a work directory under `workdir`, prepared
/// from `checkout`, once per mode of `modes`, and returns what is wrong
/// with what it and the gate made of each.
#[must_use]
pub fn review_run_reads_logs(checkout: &Checkout, workdir: &Path, modes: &[Mode]) -> Vec<String> {
    run_modes(checkout, workdir, modes, mode_problems)
}

/// Runs `review-run` on a work directory under `workdir`, prepared
/// from `checkout`, once per mode of [`Mode::LISTED`], and returns what
/// is wrong with the list of what it did not review whole (ENG-38).
#[must_use]
pub fn review_run_lists_what_it_did_not_review(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    run_modes(checkout, workdir, &Mode::LISTED, |mode, wrote, _| {
        listed_problems(mode, wrote)
    })
}

/// Runs `review-run` once per mode of `modes`, as
/// [`review_run_reads_logs`] says, and returns what `problems_of` finds
/// wrong with what it and the gate wrote, given the mode and how many
/// times the specialist ran.
fn run_modes(
    checkout: &Checkout,
    workdir: &Path,
    modes: &[Mode],
    problems_of: impl Fn(Mode, &Wrote, usize) -> Vec<String>,
) -> Vec<String> {
    let mut problems = Vec::new();
    for &mode in modes {
        let dir = workdir.join(mode.name());
        if let Err(e) = prepare(checkout, &dir) {
            problems.push(e);
            continue;
        }
        let host = LogHost::new(mode);
        let args = [
            "--workdir".to_owned(),
            dir.display().to_string(),
            "--breaker-fraction=1".to_owned(),
        ];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = review_run::cli::run(&host, args, &mut out, &mut err);
        if code != review_run::cli::EXIT_OK {
            let err = String::from_utf8_lossy(&err);
            problems.push(format!(
                "{}: review-run exited {code}: {}",
                mode.name(),
                err.lines().last().unwrap_or_default()
            ));
            continue;
        }
        problems.extend(problems_of(mode, &Wrote::read(&dir), host.runs()));
    }

    problems
}

#[cfg(test)]
mod tests;
