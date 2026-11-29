//! How the review reads a specialist's run log, whatever result the run
//! ended with (ENG-40). Its report is assembled from the lines it
//! stated, split into what reads and what does not, and ended with an
//! outcome its lines give, the specialist's own when it agrees: a line
//! that says it is no finding is set aside and counted, a finding off
//! its form is read as the finding it states and its slip counted, a
//! finding-shaped line that does not read is kept at the place it names
//! in no form, for its generalist to weigh as it states, and counted,
//! and one that names no place is named on its own, neither discarding
//! the findings beside it. Whether the specialist read its
//! whole diff is decided from the `Read` calls its log shows, never from
//! what it says: each range of its diff file no read covered is named.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{self, Path, PathBuf};

use review_bundle::cli::DIFFS;
use review_eval::coverage;
use review_eval::log::{ReadCall, RunLog};
use review_gate::report::{
    CUT_BEFORE_STATING, Reason, assemble, outcome_line, split_with, states_nothing, with_outcome,
};
use serde::{Deserialize, Serialize};

use crate::REVIEW;

/// The lines of the specialists' reports the review set aside as no
/// finding, the notes of the findings it read off their form, and the
/// lines it kept in no form for their generalist, beside the review
/// outcome.
pub const IGNORED: &str = "review/ignored.json";

/// A line of a specialist's report the review set aside, the note of
/// a finding it read off its form, a line it kept in no form, or a line
/// it could not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportLine {
    /// The specialist.
    pub agent: String,
    /// The part of its split diff, from one; absent when it ran whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<usize>,
    /// Its 1-based number in the report as its log assembles it.
    pub line: usize,
    /// The line, trimmed.
    pub text: String,
    /// Why it is set aside, or the problem the report check gives it.
    pub why: String,
}

impl ReportLine {
    /// Whether it notes a finding the review read off its form: the
    /// finding stands in the report, in its form, and this line counts
    /// the slip.
    #[must_use]
    pub fn off_form(&self) -> bool {
        self.why == Reason::OffForm.to_string()
    }

    /// Whether it is a line the review could not read, kept in the
    /// report at the place it names, in no form, for its generalist to
    /// weigh as it states.
    #[must_use]
    pub fn no_form(&self) -> bool {
        self.why == Reason::NoForm.to_string()
    }
}

/// How many of `lines`, the report lines the review lists in
/// [`IGNORED`], are set aside as no finding, then how many note a
/// finding read off its form, then how many it kept in no form.
#[must_use]
pub fn tally(lines: &[ReportLine]) -> (usize, usize, usize) {
    let off_form = lines.iter().filter(|line| line.off_form()).count();
    let no_form = lines.iter().filter(|line| line.no_form()).count();

    (lines.len() - off_form - no_form, off_form, no_form)
}

/// What the review's summary says of `lines`, the report lines it
/// lists in [`IGNORED`]: how many are set aside as no finding, how
/// many note a finding read off its form, and how many it kept in no
/// form, each sentence left out when it counts none.
#[must_use]
pub fn summary(lines: &[ReportLine]) -> String {
    let (aside, off_form, no_form) = tally(lines);
    let said = |what: &str, n: usize| {
        let lines = crate::outcome::counted(n, "line");
        format!(" {what}: {lines} of the specialists' reports ({IGNORED}).")
    };
    let mut out = String::new();
    if aside > 0 {
        out.push_str(&said("Set aside as no finding", aside));
    }
    if off_form > 0 {
        out.push_str(&said(
            "Read off its form, as the finding it states",
            off_form,
        ));
    }
    if no_form > 0 {
        out.push_str(&said(
            "Kept at its place in no form, for its generalist to weigh as it states",
            no_form,
        ));
    }

    out
}

/// A specialist's report as the review reads it from its log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    /// The lines that read, ended with its outcome line.
    pub report: String,
    /// That outcome line: what the review takes as its answer.
    pub answer: String,
    /// The lines set aside as no finding, the notes of the findings read
    /// off their form, and the lines kept in no form for the generalist.
    pub ignored: Vec<ReportLine>,
    /// The finding-shaped lines that do not read and name no place.
    pub unreadable: Vec<ReportLine>,
    /// Whether its run ended without a successful result before it
    /// stated any line or an outcome: never a clean pass, its report
    /// ends with [`CUT_BEFORE_STATING`], not an outcome derived from no
    /// lines.
    pub stated_nothing: bool,
}

/// The report of specialist `agent`, or of its part `part`, read from
/// `texts`, its log's text blocks, and `answer`, its final answer, each
/// id held to `known`, as a run that ended with a successful result.
#[must_use]
pub fn read(
    who: (&str, Option<usize>),
    texts: &[String],
    answer: &str,
    known: &BTreeSet<String>,
) -> Read {
    read_as(who, (texts, answer), known, false)
}

/// The report of specialist `agent`, or of its part `part`, read from
/// its run's `log`, whatever result it ended with, each id held to
/// `known`: a run that ended without a successful result and stated no
/// line and no outcome ([`states_nothing`]) is marked so.
#[must_use]
pub fn read_run(who: (&str, Option<usize>), log: &RunLog, known: &BTreeSet<String>) -> Read {
    read_as(who, (&log.texts, &log.answer), known, !log.succeeded())
}

/// [`read`], of a run that was `cut` off before a successful result
/// when it was.
fn read_as(
    (agent, part): (&str, Option<usize>),
    (texts, answer): (&[String], &str),
    known: &BTreeSet<String>,
    cut: bool,
) -> Read {
    let split = split_with(&assemble(texts, answer, None), Some(known));
    let stated_nothing = cut && states_nothing(texts, answer);
    let ending = if stated_nothing {
        CUT_BEFORE_STATING
    } else {
        answer
    };
    let report = with_outcome(&split.clean, ending);
    let line = |line: usize, text: String, why: String| ReportLine {
        agent: agent.to_owned(),
        part,
        line,
        text,
        why,
    };

    Read {
        answer: answer_of(&report),
        ignored: split
            .ignored
            .into_iter()
            .map(|i| line(i.line, i.text, i.reason.to_string()))
            .collect(),
        unreadable: split
            .unreadable
            .into_iter()
            .map(|u| line(u.line, u.text, u.problem.to_string()))
            .collect(),
        report,
        stated_nothing,
    }
}

/// The outcome line `report` ends with, or nothing when it ends with
/// none.
#[must_use]
pub fn answer_of(report: &str) -> String {
    outcome_line(report).map_or_else(String::new, |(line, _)| line.to_owned())
}

/// The diff file whose log stem is `stem`, a specialist's name or a
/// part's, relative to the work directory.
#[must_use]
pub fn diff_file(stem: &str) -> String {
    format!("{REVIEW}/{DIFFS}/{stem}.diff")
}

/// Why the run of `stem`, whose log is `log`, did not read its whole
/// diff under `workdir`: the ranges of it no read covered, or that
/// its diff is not there or does not read; none when it read every line
/// of it, an empty diff having none. Every specialist, and every part,
/// is told to read its diff, so one not found is never a whole review.
/// Only a read of that very file counts: one whose path the file system
/// resolves to it, relative paths and those under the directory its run
/// started in taken under the work directory ([`resolved`]), or one
/// naming it, relative paths taken under the work directory, under the
/// work directory as named or as resolved ([`coverage::unread`]).
#[must_use]
pub fn uncovered(workdir: &Path, stem: &str, log: &RunLog) -> Option<String> {
    let rel = diff_file(stem);
    let path = workdir.join(&rel);
    let text = match fs::read(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Some(format!(
                "its diff {rel} was not found, so no read of it can be shown"
            ));
        }
        Err(e) => return Some(format!("its diff {rel} does not read: {e}")),
    };
    let total = String::from_utf8_lossy(&text).lines().count();
    // The work directory as named and as resolved: an agent's tool may
    // log either in an absolute path.
    let roots: Vec<PathBuf> = [path::absolute(workdir).ok(), fs::canonicalize(workdir).ok()]
        .into_iter()
        .flatten()
        .collect();
    let roots: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    let reads = resolved(log, workdir, &path, &rel);
    let unread = coverage::unread(&reads, &roots, &rel, total);
    (!unread.is_empty()).then(|| {
        let held = if total == 1 { "line" } else { "lines" };
        format!(
            "its log shows no Read of {} of {rel}, of {total} {held}",
            ranges(&unread)
        )
    })
}

/// The reads `log` shows, each whose path the file system resolves to
/// `diff` named by `rel`, the diff's path under `workdir`. A relative
/// path, or one under the directory the run started in, is taken under
/// `workdir`, so a part an earlier run kept is held to the same diff as
/// a fresh one. So a read that climbs back out of the pull request's
/// tree to the diff covers it, and a link in that tree, which the file
/// system follows before the `..` after it, never makes a file of the
/// same name stand in for it.
fn resolved(log: &RunLog, workdir: &Path, diff: &Path, rel: &str) -> Vec<ReadCall> {
    let diff = fs::canonicalize(diff).ok();
    log.reads
        .iter()
        .map(|read| {
            let logged = Path::new(&read.path);
            let under = logged.strip_prefix(&log.cwd).unwrap_or(logged);
            let at = fs::canonicalize(workdir.join(under)).ok();
            let path = if diff.is_some() && at == diff {
                rel.to_owned()
            } else {
                read.path.clone()
            };
            ReadCall {
                path,
                ..read.clone()
            }
        })
        .collect()
}

/// `ranges`, 1-based and inclusive, said: `line 7`, `lines 1-40, 81`.
fn ranges(ranges: &[(usize, usize)]) -> String {
    let mut said = String::new();
    for (start, end) in ranges {
        if !said.is_empty() {
            said.push_str(", ");
        }
        if start == end {
            let _ = write!(said, "{start}");
        } else {
            let _ = write!(said, "{start}-{end}");
        }
    }
    let one = matches!(ranges, [(start, end)] if start == end);

    format!("{} {said}", if one { "line" } else { "lines" })
}

#[cfg(test)]
mod tests;
