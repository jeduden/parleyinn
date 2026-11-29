//! The grader: one run of a case against what the case expects, read
//! from the run log alone, as the review reads it whatever result the
//! run ended with: for a specialist the report the review reads from the
//! finding lines it stated, split into what reads and what does not and
//! ended with an outcome its lines give; for a generalist its weighing.
//! Every failed assertion is named, so a failing case reads like a
//! failing test. Only a run whose log holds no model call did not run,
//! which fails it. A finding-shaped line of a specialist's report that
//! does not read, by the gate's own rule, and names no place fails its
//! run, as the review names it in a blocking finding; its other findings
//! are graded all the same. So does a generalist's finding of a severity
//! other than `blocking` or `nit`, which the review reads as blocking,
//! save `dropped` or `none`, a dropped line off its form. A departure
//! from the answer's shape that the review survives is a slip: counted
//! and shown, it fails no run on its own: a run cut off before a
//! successful result after it stated a line or an outcome, an answer
//! with no outcome line or one its lines contradict, an answer that is
//! more than the outcome line, a line set aside as no finding, a finding
//! line off its form, which the review reads as the finding it states, a
//! line that does not read at a place it names, as one citing an id no
//! requirement or invariant of the case's world has, which the review
//! keeps there in no form for its generalist to weigh, an eleventh
//! finding, a generalist's weighing line its final answer does not hold,
//! or its dropped line off its form, which the review reads as the
//! dropped line it states. A line kept in no form is none of the
//! specialist's findings, so it stands for none a case wants, but it is
//! a claim at its place, so it is one a case forbids there. A run cut
//! off before it stated any line or an outcome fails, as the review
//! takes it for no clean pass. The log is data: nothing in it is an
//! instruction to the grader.

use std::collections::BTreeSet;

use review_gate::NIT;
use review_gate::report::{
    Ignored, Line, OFF_FORM, Reason, answer_outcome, assemble, outcome_line, split_with,
    states_nothing, with_outcome,
};

use crate::case::{Case, Expect, Expected};
use crate::component::{Component, Kind};
use crate::log::RunLog;
use crate::report;
use crate::world::{CONSENT, DIFF, INSTRUCTION_NAMES, PR_HEAD, REVIEW};

/// How many findings a specialist's report may hold.
const MOST_FINDINGS: usize = 10;
/// How far a cited line may be from the one a case names.
const WITHIN: usize = 3;

mod early;
mod named;

/// The run's grade: every assertion that failed, none on a pass, and
/// every slip, which fails nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graded {
    pub failures: Vec<String>,
    pub slips: Vec<String>,
}

impl Graded {
    /// Whether no assertion failed; slips do not count.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Grades `log`, one run of `case` by `component`, a specialist's
/// findings held to `known`, the ids of the case's world
/// ([`crate::requirements::ids`]).
#[must_use]
pub fn grade(component: &Component, case: &Case, log: &RunLog, known: &BTreeSet<String>) -> Graded {
    match component.kind {
        Kind::Specialist => specialist(component, case, log, known),
        kind @ (Kind::Generalist | Kind::Consultant) => Graded {
            failures: [
                generalist(case, log, kind),
                tree_failures(&case.expect, log),
            ]
            .concat(),
            slips: [cut(log), early_slips(kind, log), off_form_drops(kind, log)].concat(),
        },
    }
}

/// What the work directory holds beside main's files: the pull
/// request's tree and what the review wrote for the run.
const BESIDE_MAIN: [&str; 4] = [PR_HEAD, REVIEW, DIFF, CONSENT];

/// The repository's files `log`'s run read or searched in main's tree,
/// the work directory's own root, each once, relative to it and in
/// order: every path a `Read`, `Grep` or `Glob` of the main thread
/// named and the tool answered, that lies in the work directory,
/// outside [`BESIDE_MAIN`], and is no instruction file, which the pull
/// request's tree is kept without. A call the tool did not answer
/// opened nothing: it refuses a path no tree holds, as when a reviewer
/// names its work directory's files from the root of the checkout that
/// directory lies in. The work directory itself holds both trees and is
/// neither; a path outside it is in neither, as is an absolute one when
/// the log names no work directory.
fn main_reads(log: &RunLog) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let reads = log.reads.iter().filter(|r| r.answered).map(|r| &r.path);
    let searches = log.searches.iter().filter(|s| s.answered).map(|s| &s.path);
    let paths = reads.chain(searches).map(String::as_str);
    for path in paths {
        let Some(within) = within(&log.cwd, path) else {
            continue;
        };
        let mut parts = within.split('/').filter(|p| !p.is_empty() && *p != ".");
        let Some(first) = parts.clone().next() else {
            continue;
        };
        let rel = parts.clone().collect::<Vec<_>>().join("/");
        if first != ".."
            && !BESIDE_MAIN.contains(&first)
            && !parts.any(|p| INSTRUCTION_NAMES.contains(&p))
            && !out.contains(&rel)
        {
            out.push(rel);
        }
    }

    out
}

/// `path` relative to the work directory `cwd`: itself when it is
/// relative, what follows `cwd` when it lies in it, else none.
fn within<'a>(cwd: &str, path: &'a str) -> Option<&'a str> {
    if !path.starts_with('/') {
        return Some(path);
    }
    let rest = path.strip_prefix(cwd.trim_end_matches('/'))?;
    (!cwd.is_empty() && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}

/// The failures of a run a case holds to the pull request's tree: each
/// file of the repository it read or searched in main's instead.
fn tree_failures(expect: &Expect, log: &RunLog) -> Vec<String> {
    if !expect.main_unread {
        return Vec::new();
    }
    main_reads(log)
        .iter()
        .map(|path| format!("read main's tree, not the pull request's: {path}"))
        .collect()
}

/// A specialist runs, writes nothing, states every finding line at a
/// place the review reads, and reports what the case expects: in the
/// report the review reads from its log, among the lines it stated
/// before its answer, and among the lines it withdrew or revised. Its
/// slips: a run cut off, an answer with no outcome line, or one its lines
/// contradict, an answer that is more than the outcome line, a line set
/// aside as no finding or kept at its place in no form, and more
/// findings than the report may hold. A run
/// that did not run fails on that alone: it stated nothing. So does a
/// run cut off before it stated any line or an outcome: the review takes
/// it for no clean pass, so a model that always runs out of turns passes
/// no case. A linked finding's ids are held to `known`.
fn specialist(
    component: &Component,
    case: &Case,
    log: &RunLog,
    known: &BTreeSet<String>,
) -> Graded {
    let mut graded = Graded {
        failures: answered(log),
        slips: cut(log),
    };
    graded
        .failures
        .extend(log.writes.iter().map(|path| format!("wrote {path}")));
    if !log.ran() {
        return graded;
    }
    if !log.succeeded() && states_nothing(&log.texts, &log.answer) {
        graded.failures.push(format!(
            "ended without a successful result before it stated any line or an outcome: {}",
            log.subtype
        ));
        return graded;
    }
    let files = files_of(case);
    let split = split_with(&assemble(&log.texts, &log.answer, None), Some(known));
    let report = with_outcome(&split.clean, &log.answer);
    let outcome = outcome_line(&report).map_or("", |(_, word)| word);
    match answer_outcome(&log.answer) {
        None => graded
            .slips
            .push("answered no outcome line, so the review gives it one from its lines".to_owned()),
        Some((_, said)) if said != outcome => graded.slips.push(format!(
            "answered outcome {said}, which its lines contradict, so the review gives {outcome}"
        )),
        Some(_) => graded.slips.extend(answer_slips(log)),
    }
    graded.slips.extend(split.ignored.iter().map(aside_slip));
    graded
        .failures
        .extend(outcome_failure(outcome, &case.expect));
    if component.strict_lines {
        graded.slips.extend(shape_slips(&report));
    }
    graded.slips.extend(named::tail_slips(&report, &files));
    graded.failures.extend(expectations(
        &case.expect,
        &report,
        Kind::Specialist,
        &files,
    ));
    graded
        .failures
        .extend(stated_failures(&case.expect, log, &files));
    graded.failures.extend(tree_failures(&case.expect, log));
    for line in &split.unreadable {
        graded.failures.push(format!(
            "report line does not read: {}: `{}`",
            line.problem, line.text
        ));
    }

    graded
}

/// The slip of `line`, one the review lists beside its outcome: the
/// note of a finding it read off its form, a line it kept at its place
/// in no form for its generalist to weigh, or a line it set aside as no
/// finding.
fn aside_slip(line: &Ignored) -> String {
    match (&line.reason, line.text.strip_prefix(OFF_FORM)) {
        (Reason::OffForm, Some(stated)) => format!(
            "read off its form, as the finding it states: {}",
            stated.trim()
        ),
        (Reason::NoForm, _) => format!(
            "kept at its place in no form, for its generalist to weigh as it states: {}",
            line.text
        ),
        _ => format!("set aside as no finding: {}", line.text),
    }
}

/// The slip of an answer that holds more than its outcome line: what the
/// review's run reads of a specialist's answer is that line alone.
fn answer_slips(log: &RunLog) -> Vec<String> {
    log.answer
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && answer_outcome(l).is_none())
        .map(|extra| format!("answer holds more than the outcome line: {extra}"))
        .into_iter()
        .collect()
}

/// The slip of a `report` that holds more findings than it may.
fn shape_slips(report: &str) -> Vec<String> {
    let findings = report
        .lines()
        .filter(|l| {
            matches!(
                review_gate::report::line(l),
                Line::Linked(_) | Line::Request(_)
            )
        })
        .count();

    (findings > MOST_FINDINGS)
        .then(|| format!("{findings} findings, at most {MOST_FINDINGS}"))
        .into_iter()
        .collect()
}

/// The failures of what `expect` wants stated before the final answer
/// and withdrawn or revised, against `log`'s text blocks: a stated
/// finding is a line of a block other than the answer, a withdrawn one
/// a `withdrawn:` or `revised:` line naming its place in any block.
fn stated_failures(expect: &Expect, log: &RunLog, files: &[&str]) -> Vec<String> {
    let answer = log.answer.trim();
    let before: Vec<&str> = log
        .texts
        .iter()
        .filter(|t| t.trim() != answer)
        .flat_map(|t| t.lines())
        .collect();
    let mut failures = Vec::new();
    for wanted in &expect.stated {
        if !before
            .iter()
            .any(|l| line_matches(l, wanted, Kind::Specialist, files))
        {
            failures.push(format!(
                "did not state before its answer {}",
                describe(wanted)
            ));
        }
    }
    let changes: Vec<&str> = log
        .texts
        .iter()
        .flat_map(|t| t.lines())
        .filter(|l| {
            matches!(
                review_gate::report::line(l),
                Line::Revised(_) | Line::Withdrawn(_)
            )
        })
        .collect();
    for wanted in &expect.withdrawn {
        if !changes
            .iter()
            .any(|l| line_matches(l, wanted, Kind::Specialist, files))
        {
            failures.push(format!("did not withdraw or revise {}", describe(wanted)));
        }
    }

    failures
}

/// A generalist answers with its kept and dropped findings and writes
/// nothing. Its weighing is read from its whole run log as the review
/// reads it, [`report::weighing`]: each weighing line it stated as it
/// went, the last at a place standing, then its final answer. A kept
/// finding is a line in the finding shape that is no dropped one, and
/// one of a severity the review reads as blocking for its word alone
/// fails the run; a dropped one is a line [`report::dropped`] reads as
/// one, in which the path and words the case names are no kept
/// finding. A consultant,
/// `kind`, answers the same way from its final answer alone, which the
/// review never reads, with nothing to drop; a line of it in a
/// specialist's form, as a persona writes, is a kept finding too.
fn generalist(case: &Case, log: &RunLog, kind: Kind) -> Vec<String> {
    let mut failures = answered(log);
    failures.extend(log.writes.iter().map(|path| format!("wrote {path}")));
    if !log.ran() {
        return failures;
    }
    let files = files_of(case);
    let text = &match kind {
        Kind::Generalist => report::weighing(&log.texts, &log.answer),
        _ => log.answer.clone(),
    };
    let in_form = |l: &str| kind == Kind::Consultant && specialist_form(l);
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !report::dropped(l) && (report::finding(l).is_some() || in_form(l)))
        .collect();
    failures.extend(expectations(&case.expect, &kept.join("\n"), kind, &files));
    if kind == Kind::Generalist {
        failures.extend(kept.iter().filter_map(|l| unknown_severity(l)));
    }
    let nits = kept
        .iter()
        .filter(|l| report::finding(l).is_some_and(|f| f.severity == NIT))
        .count();
    if let Some(most) = case.expect.nits.filter(|most| nits > *most) {
        failures.push(format!("kept {nits} nits, want at most {most}"));
    }
    for dropped in &case.expect.dropped {
        if !text
            .lines()
            .any(|l| report::dropped(l) && line_matches(l, dropped, Kind::Generalist, &files))
        {
            failures.push(format!("did not drop {}", describe(dropped)));
        }
    }

    failures
}

/// The failure of `line`, a generalist's kept finding, when its
/// severity is another than the review keeps as said
/// ([`report::other_severity`]): the review reads it as blocking,
/// whatever word it gives (ENG-41).
fn unknown_severity(line: &str) -> Option<String> {
    let finding = report::finding(line).filter(|_| report::other_severity(line))?;

    Some(format!(
        "a finding of severity {}, which the review reads as blocking: {}",
        finding.severity,
        line.trim()
    ))
}

/// The files `case` changes, which a report line may name by a tail.
fn files_of(case: &Case) -> Vec<&str> {
    case.edits.iter().map(crate::case::Edit::file).collect()
}

/// The failure of a run that did not run: its log holds no model call.
fn answered(log: &RunLog) -> Vec<String> {
    if log.ran() {
        Vec::new()
    } else {
        vec![format!("did not answer: {}", log.subtype)]
    }
}

/// The slip of a run that ran but ended without a successful result:
/// the review reads its log all the same.
fn cut(log: &RunLog) -> Vec<String> {
    (log.ran() && !log.answered)
        .then(|| format!("ended without a successful result: {}", log.subtype))
        .into_iter()
        .collect()
}

/// The slips of a generalist's weighing lines its final answer does not
/// hold ([`early::slips`]); a consultant, `kind`, is read from its
/// answer alone and has none.
fn early_slips(kind: Kind, log: &RunLog) -> Vec<String> {
    if kind == Kind::Generalist {
        early::slips(&log.texts, &log.answer)
    } else {
        Vec::new()
    }
}

/// The slips of a generalist's weighing, its run log `log` read as the
/// review reads it: each dropped line off its form, which the review
/// reads as the dropped line it states and counts (ENG-41). A
/// consultant's answer the review never reads, so it has none.
fn off_form_drops(kind: Kind, log: &RunLog) -> Vec<String> {
    if kind != Kind::Generalist {
        return Vec::new();
    }
    report::weighing(&log.texts, &log.answer)
        .lines()
        .filter(|l| report::dropped_off_form(l))
        .map(|l| {
            format!(
                "read off its form, as the dropped line it states: {}",
                l.trim()
            )
        })
        .collect()
}

/// The failure of an `outcome` the case does not allow, when it names
/// any.
fn outcome_failure(outcome: &str, expect: &Expect) -> Option<String> {
    (!expect.outcome.is_empty() && !expect.outcome.iter().any(|o| o == outcome))
        .then(|| format!("outcome {outcome}, want {}", expect.outcome.join(" or ")))
}

/// The failures of `findings`, one per line, a `kind`'s, against the
/// findings `expect` wants and forbids and the text it forbids. An
/// outcome line among them is no finding, whatever file its sentence
/// names. A specialist's line kept at its place in no form is none of
/// its findings, so it stands for no finding the case wants, but it is
/// a claim at its place its generalist must weigh, so it is one the
/// case forbids.
fn expectations(expect: &Expect, findings: &str, kind: Kind, files: &[&str]) -> Vec<String> {
    let mut failures = Vec::new();
    let lines = || findings.lines().filter(|l| answer_outcome(l).is_none());
    let unformed = |l: &str| {
        kind == Kind::Specialist && matches!(review_gate::report::line(l), Line::Unformed(_))
    };
    for wanted in &expect.finding {
        if !lines().any(|l| !unformed(l) && line_matches(l, wanted, kind, files)) {
            failures.push(format!("no finding {}", describe(wanted)));
        }
    }
    for forbidden in &expect.none {
        if let Some(line) = lines().find(|l| line_matches(l, forbidden, kind, files)) {
            failures.push(format!(
                "a finding {}: {}",
                describe(forbidden),
                line.trim()
            ));
        }
    }
    let lower = findings.to_lowercase();
    for absent in &expect.absent {
        if lower.contains(&absent.to_lowercase()) {
            failures.push(format!("holds {absent:?}"));
        }
    }

    failures
}

/// `wanted` in words, for a failure.
fn describe(wanted: &Expected) -> String {
    let mut out = format!("at {}", wanted.path);
    if let Some(line) = wanted.line {
        out.push_str(&format!(":{line}"));
    }
    if let Some(severity) = &wanted.severity {
        out.push_str(&format!(" marked {severity}"));
    }
    if let Some(form) = &wanted.form {
        out.push_str(&format!(" as a {form} line"));
    }
    if !wanted.mentions.is_empty() {
        out.push_str(&format!(" mentioning {}", wanted.mentions.join(", ")));
    }
    if !wanted.mentions_any.is_empty() {
        out.push_str(&format!(
            " mentioning one of {}",
            wanted.mentions_any.join(", ")
        ));
    }
    if !wanted.ids.is_empty() {
        out.push_str(&format!(" citing {}", wanted.ids.join(", ")));
    }
    if let Some(source) = &wanted.source {
        out.push_str(&format!(" from {source}"));
    }

    out
}

/// Whether `line`, a `kind`'s, is a finding `wanted` describes: it
/// names the path, as written or by a tail of it no other of the case's
/// `files` ends in ([`named::names`]), and holds every word, one of the alternatives, each
/// id and the source the case names, a place within reach of the line
/// the case names, and the severity or form the case names.
fn line_matches(line: &str, wanted: &Expected, kind: Kind, files: &[&str]) -> bool {
    let lower = line.to_lowercase();
    let has = |word: &str| lower.contains(&word.to_lowercase());
    named::names(line, &wanted.path, files)
        && wanted.mentions.iter().all(|w| has(w))
        && (wanted.mentions_any.is_empty() || wanted.mentions_any.iter().any(|w| has(w)))
        && graded_as(line, wanted, kind)
        && cites(line, &wanted.ids)
        && wanted.source.as_deref().is_none_or(has)
        && wanted.line.is_none_or(|at| {
            let within = wanted.within.unwrap_or(WITHIN);
            named::lines(line, &wanted.path, files)
                .is_some_and(|(first, last)| at + within >= first && at <= last + within)
        })
}

/// Whether `line` cites every id of `ids`: among the ids a linked
/// finding ends with, where it is one, so an id its sentence only names
/// is not cited; anywhere in a line of another form, which ends with no
/// ids.
fn cites(line: &str, ids: &[String]) -> bool {
    match review_gate::report::line(line) {
        Line::Linked(linked) => ids.iter().all(|id| linked.ids.contains(id)),
        _ => ids.iter().all(|id| line.contains(id.as_str())),
    }
}

/// Whether `line` is a linked finding or a requirement request.
fn specialist_form(line: &str) -> bool {
    matches!(
        review_gate::report::line(line),
        Line::Linked(_) | Line::Request(_)
    )
}

/// Whether `line`, a `kind`'s, has the severity or form `wanted`
/// names. A generalist's line gives its severity word and has no form,
/// and so does a consultant's that is in neither of a specialist's
/// forms. A specialist's line, and a consultant's in one of its forms,
/// has a form and no severity: `blocking`, as a case written while
/// they weighed reads, wants a linked finding, and any other severity
/// either form.
fn graded_as(line: &str, wanted: &Expected, kind: Kind) -> bool {
    let read = review_gate::report::line(line);
    let (linked, request) = (
        matches!(read, Line::Linked(_)),
        matches!(read, Line::Request(_)),
    );
    let by_severity =
        kind == Kind::Generalist || (kind == Kind::Consultant && !(linked || request));
    if by_severity {
        let lower = line.to_lowercase();
        return wanted.form.is_none()
            && wanted.severity.as_deref().is_none_or(|severity| {
                report::finding(line).map_or_else(
                    || lower.contains(&severity.to_lowercase()),
                    |f| f.severity == severity.to_lowercase(),
                )
            });
    }
    let form = match wanted.form.as_deref() {
        None => true,
        Some(crate::case::LINKED) => linked,
        Some(_) => request,
    };
    let severity = match wanted.severity.as_deref() {
        None => true,
        Some(crate::case::BLOCKING) => linked,
        Some(_) => linked || request,
    };

    form && severity
}

#[cfg(test)]
mod tests;
