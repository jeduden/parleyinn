//! What a specialist's report states, set apart from what it does not
//! (ENG-40, I6). A line that is no finding, or does not read as one,
//! must not discard the findings beside it: [`split`] keeps the lines
//! that read, sets aside the ones that say they are no finding and the
//! notes of a finding read off its form, each with why, keeps each one
//! that does not read at the place it names, in no form
//! ([`super::NO_FORM`]), a line its specialist wrote in that form among
//! them, for its generalist to weigh as it states, and names each one
//! that names no place with the problem the report check gives it, so
//! none is dropped unseen. [`with_outcome`] then ends the lines that
//! read with an outcome that agrees with them.

use std::collections::BTreeSet;
use std::fmt;

use super::{
    ALL_WELL, ALL_WELL_WORDS, DASHES, FINDINGS, Line, MARKUP, OFF_FORM, Problem, REVISED,
    TEMPLATE_PLACE, WITHDRAWN, WITHDREW_NOTHING, all_well, answer_outcome, at_template, bare,
    defect_marked, form_problem, line, no_form, outcome_of, place, report_check, split_dashes,
    strip_word, unknown_id,
};

/// A report split into the lines that read and those that do not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// Every line that reads, the outcome line among them, and each line
    /// that does not read kept at its place in no form, in order.
    pub clean: String,
    /// The lines that say they are no finding, and the notes of a
    /// finding read off its form, set aside, and the lines kept in no
    /// form as their specialist wrote them.
    pub ignored: Vec<Ignored>,
    /// The finding, revision and withdrawal lines that do not read and
    /// name no place.
    pub unreadable: Vec<Unreadable>,
}

/// A line set aside: it says it is no finding, or notes a finding
/// read off its form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ignored {
    /// Its 1-based line number in the report split.
    pub line: usize,
    /// The line, trimmed.
    pub text: String,
    /// Why it is set aside.
    pub reason: Reason,
}

/// A finding, revision or withdrawal line that does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// Its 1-based line number in the report split.
    pub line: usize,
    /// The line, trimmed.
    pub text: String,
    /// What the report check refuses it for.
    pub problem: Problem,
}

/// Why a line is set aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// It says all is well at its place, or is the note that says so
    /// ([`ALL_WELL`]).
    AllWell,
    /// It is the note a withdrawal that removed nothing left
    /// ([`WITHDREW_NOTHING`]).
    WithdrewNothing,
    /// It is a revision or withdrawal whose place is a placeholder.
    Placeholder,
    /// It is the note beside a finding the assembly read off its form
    /// ([`OFF_FORM`]): the finding stands, in its form, and the note
    /// counts the slip.
    OffForm,
    /// It does not read, yet names a place: the report keeps it there in
    /// no form ([`super::NO_FORM`]), for its generalist to weigh as it
    /// states, and this line counts it.
    NoForm,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AllWell => "says all is well, which is not a finding",
            Self::WithdrewNothing => "notes a withdrawal that removed nothing",
            Self::Placeholder => "names a placeholder where its place belongs, not a file and line",
            Self::OffForm => "is a finding off its form, read as the finding it states",
            Self::NoForm => {
                "is in no form, kept at its place for its generalist to weigh as it states"
            }
        })
    }
}

/// `report` split into what reads and what does not, each id held to
/// its shape alone: [`split_with`] with no known ids.
#[must_use]
pub fn split(report: &str) -> Split {
    split_with(report, None)
}

/// `report` split into what reads and what does not. With `known`, a
/// finding citing an id outside it does not read. A line that does not
/// read and names a place is kept there in no form ([`no_form`]) and
/// listed as such; one that names none is named with its problem.
#[must_use]
pub fn split_with(report: &str, known: Option<&BTreeSet<String>>) -> Split {
    let mut out = Split {
        clean: String::new(),
        ignored: Vec::new(),
        unreadable: Vec::new(),
    };
    for (at, raw) in report.lines().enumerate() {
        let number = at + 1;
        let text = raw.trim().to_owned();
        if let Some(reason) = reason(raw) {
            out.ignored.push(Ignored {
                line: number,
                text,
                reason,
            });
        } else if let Some(problem) = problem(raw, number, known) {
            match stated_at(raw) {
                Some((path, at)) => {
                    out.clean.push_str(&no_form(&path, at, &text));
                    out.clean.push('\n');
                    out.ignored.push(Ignored {
                        line: number,
                        text,
                        reason: Reason::NoForm,
                    });
                }
                None => out.unreadable.push(Unreadable {
                    line: number,
                    text,
                    problem,
                }),
            }
        } else {
            out.clean.push_str(raw);
            out.clean.push('\n');
        }
    }

    out
}

/// The place `text`, a line that does not read, names: the place its
/// first part before a dash is, or ends with after a label, after the
/// `revised:` or `withdrawn:` it may start with, or its first word when
/// no spaced dash follows it; none when it names no file and line, as
/// the forms' template does.
fn stated_at(text: &str) -> Option<(String, usize)> {
    let read = bare(text);
    let read = strip_word(read, REVISED)
        .or_else(|| strip_word(read, WITHDRAWN))
        .unwrap_or(read);
    let solid = |at: &(String, usize)| !at.0.contains(char::is_whitespace);
    let first = split_dashes(read).first().copied().unwrap_or_default();
    place(first)
        .filter(solid)
        .or_else(|| {
            first
                .split_whitespace()
                .last()
                .and_then(place)
                .filter(solid)
        })
        .or_else(|| {
            let (head, _) = read.split_once(' ').unwrap_or((read, ""));
            place(
                head.trim_end_matches(DASHES)
                    .trim_end_matches([':', ',', ';']),
            )
            .filter(solid)
        })
}

/// Why `text`, a report's line, is no finding, or none when it may be
/// one.
fn reason(text: &str) -> Option<Reason> {
    let read = bare(text);
    if strip_word(read, ALL_WELL).is_some() {
        return Some(Reason::AllWell);
    }
    if strip_word(read, WITHDREW_NOTHING).is_some() {
        return Some(Reason::WithdrewNothing);
    }
    if strip_word(read, OFF_FORM).is_some() {
        return Some(Reason::OffForm);
    }
    if line(text) != Line::Malformed {
        return None;
    }
    if placeholder(text) {
        Some(Reason::Placeholder)
    } else {
        (says_all_well(text) && !at_template(text)).then_some(Reason::AllWell)
    }
}

/// What the report check refuses `text`, the line at `number`, for, or
/// none when it reads. A line in the form the review keeps a line in no
/// form in ([`super::NO_FORM`]) does not read: the form is the review's,
/// so in a run log such a line is its specialist's, in no form itself.
fn problem(text: &str, number: usize, known: Option<&BTreeSet<String>>) -> Option<Problem> {
    let read = match line(text) {
        Line::Malformed | Line::Unformed(_) => return Some(form_problem(text, number)),
        Line::Revised(r) => line(&r.finding),
        read => read,
    };
    unknown_id(&read, known).map(|id| Problem::UnknownId { line: number, id })
}

/// Whether `text`, a line at a place, says all is well there: it ends
/// with one of [`ALL_WELL_WORDS`] ([`all_well`]), or the part after its
/// place starts with one, alone or before punctuation, as `a.rs:1 — no
/// finding; the call sits in a test` reads, and what follows the word
/// holds none of [`super::DEFECT_MARKERS`]: `a.rs:1 — fine; but it
/// panics` may state a defect, so it is no note.
fn says_all_well(text: &str) -> bool {
    if all_well(text) {
        return true;
    }
    let parts = split_dashes(bare(text));
    let [first, second, rest @ ..] = parts.as_slice() else {
        return false;
    };
    let second = second.trim();
    place(first).is_some_and(|(path, _)| !path.contains(char::is_whitespace))
        && ALL_WELL_WORDS.iter().any(|word| {
            strip_word(second, word).is_some()
                && second[word.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| matches!(c, ';' | ':' | ',' | '.' | '!'))
                && !defect_marked(&second[word.len()..])
                && !rest.iter().any(|part| defect_marked(part))
        })
}

/// The places the forms' templates name in place of a file and line.
const TEMPLATE_PLACES: [&str; 2] = [TEMPLATE_PLACE, "<path>:<line>"];
/// What a placeholder path ends with: an ellipsis.
const ELLIPSES: [&str; 2] = ["…", "..."];

/// Whether `text` is a revision or withdrawal whose place, before its
/// first dash, is a placeholder: one of the forms' template places, or
/// a path that ends with an ellipsis and names no line, as
/// `docs/srs/…` does. A `<` or an ellipsis elsewhere does not make one:
/// such a line does not read.
fn placeholder(text: &str) -> bool {
    let read = bare(text);
    let Some(rest) = strip_word(read, REVISED).or_else(|| strip_word(read, WITHDRAWN)) else {
        return false;
    };
    let at = split_dashes(rest)
        .first()
        .copied()
        .unwrap_or_default()
        .trim()
        .trim_matches(MARKUP);
    TEMPLATE_PLACES.iter().any(|t| at.eq_ignore_ascii_case(t))
        || (ELLIPSES.iter().any(|e| at.ends_with(e))
            && !at.contains(char::is_whitespace)
            && place(at).is_none())
}

/// The number of findings and requests `clean`, a report's lines that
/// read, states: a revision left in it counts as the finding it states.
fn stated(clean: &str) -> usize {
    clean
        .lines()
        .filter(|l| {
            matches!(
                line(l),
                Line::Linked(_) | Line::Request(_) | Line::Revised(_)
            )
        })
        .count()
}

/// The outcome `clean`, a report's lines that read, gives: findings,
/// with how many it states, when it states one, else none, saying how
/// many lines it keeps in no form for its generalist when it keeps one,
/// so the outcome never says nothing was stated beside a kept line.
#[must_use]
pub fn derived_outcome(clean: &str) -> String {
    let kept = clean
        .lines()
        .filter(|l| matches!(line(l), Line::Unformed(_)))
        .count();
    match (stated(clean), kept) {
        (0, 0) => "outcome: none — nothing stated in the run log".to_owned(),
        (0, k) => format!(
            "outcome: none — no finding in its form stated in the run log, {k} {} kept in no \
             form for its generalist",
            if k == 1 { "line" } else { "lines" }
        ),
        (1, _) => "outcome: findings — 1 finding stated in the run log".to_owned(),
        (n, _) => format!("outcome: findings — {n} findings stated in the run log"),
    }
}

/// `clean`, a report's lines that read, its outcome lines left out,
/// ended with an outcome that agrees with its lines: `answer`'s, the
/// specialist's final answer, when it gives one that agrees, else the
/// [`derived_outcome`]. So the report always ends with an outcome, and
/// never one its lines contradict.
#[must_use]
pub fn with_outcome(clean: &str, answer: &str) -> String {
    let held = stated(clean) > 0;
    let ending = answer_outcome(answer)
        .filter(|(_, word)| (*word == FINDINGS) == held)
        .map_or_else(|| derived_outcome(clean), |(l, _)| l.to_owned());
    let mut out: String = clean
        .lines()
        .filter(|l| outcome_of(l).is_none())
        .map(|l| format!("{l}\n"))
        .collect();
    out.push_str(&ending);
    out.push('\n');

    out
}

/// The outcome a specialist's report ends with when its run ended
/// without a successful result before it stated any line or an outcome
/// ([`states_nothing`]): the review's own, saying so, so it never reads
/// as the specialist's clean pass.
pub const CUT_BEFORE_STATING: &str = "outcome: none — the run ended without a successful \
                                      result before it stated any line or an outcome, so \
                                      this is no clean review";

/// Whether a specialist's run, its log's text blocks `texts` and its
/// final `answer`, stated nothing: no line of its texts is a finding,
/// request, revision, withdrawal or any finding-shaped line, or an
/// outcome line, and its answer gives no outcome line. Prose alone is
/// nothing stated.
#[must_use]
pub fn states_nothing(texts: &[String], answer: &str) -> bool {
    answer_outcome(answer).is_none()
        && texts
            .iter()
            .flat_map(|t| t.lines())
            .all(|l| line(l) == Line::Prose && outcome_of(l).is_none())
}

/// The problem with `report`, one [`with_outcome`] built, or none: the
/// report check with the report's own outcome as its answer, since the
/// outcome is the one its lines give.
#[must_use]
pub fn stated_check(report: &str, known: Option<&BTreeSet<String>>) -> Option<Problem> {
    report_check(Some(report), Some(report), known)
}

#[cfg(test)]
mod tests;
