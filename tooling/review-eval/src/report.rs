//! A report as data. A specialist's report, as the review assembles it
//! from the specialist's run log, holds its linked findings,
//! `path:line — if not addressed: <consequence> — <ID>[, <ID>...]`,
//! and its requirement requests,
//! `path:line — request: add|change|remove <requirement> — <motivation>`,
//! read by the review gate's own rule (`review_gate::report`), and ends
//! with the outcome line, `outcome: findings|none — <sentence>`. A
//! generalist's answer holds its kept findings,
//! `path:line — blocking|nit — what it breaks — its source`, and its
//! dropped ones, `dropped — path:line — why — source`: severity is the
//! generalists' alone.

pub use review_gate::report::{bare, split_dashes};

/// The outcomes a report may end with.
pub const OUTCOMES: [&str; 2] = review_gate::report::OUTCOMES;

/// One finding line of a generalist's answer, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub line: usize,
    pub severity: String,
    /// The rest of the line after the severity.
    pub text: String,
    /// The whole line as written.
    pub raw: String,
}

/// The word a generalist's dropped-finding line starts with, or gives
/// as its severity.
pub const DROPPED: &str = "dropped";

/// Whether `line` reports a dropped finding: its first word is
/// [`DROPPED`], in any case, after any list marker or emphasis, as
/// `dropped — path:line — why — source`, or it is a dropped line off its
/// form ([`dropped_off_form`]). A path that merely starts with the
/// letters, `dropped_events.rs:12`, is a finding on that path. The one
/// rule the evaluation's grader and the review's run both read a
/// generalist's answer by.
#[must_use]
pub fn dropped(line: &str) -> bool {
    bare(line).split_whitespace().next().is_some_and(|word| {
        word.trim_end_matches(['*', '_', '`', ':', ',', '.'])
            .eq_ignore_ascii_case(DROPPED)
    }) || dropped_off_form(line)
}

/// Whether `line` is a dropped line off its form: it reads as a finding
/// whose severity is [`DROPPED`] or [`NONE`], `path:line — none — …`,
/// which keeps nothing at its place, and is read as the dropped line it
/// states and counted (ENG-41).
#[must_use]
pub fn dropped_off_form(line: &str) -> bool {
    finding(line).is_some_and(|f| f.severity == DROPPED || f.severity == NONE)
}

/// The word a generalist's line starts with when it keeps, adds and
/// drops nothing.
pub const NONE: &str = "none";

/// Whether `line` says a generalist has nothing to add, in the shape
/// `none — nothing to add — source`: a first part of [`NONE`] alone,
/// in any case, after any list marker or emphasis, and a dash after it.
#[must_use]
pub fn nothing(line: &str) -> bool {
    match split_dashes(bare(line)).as_slice() {
        [first, _, ..] => first
            .trim()
            .trim_end_matches(['*', '_', '`'])
            .eq_ignore_ascii_case(NONE),
        _ => false,
    }
}

/// `line` as a generalist's finding, when it reads as one:
/// `path:line`, a dash, a severity word, a dash and the rest. A line
/// range, `path:12-20`, reads as its first line.
#[must_use]
pub fn finding(line: &str) -> Option<Finding> {
    let parts = split_dashes(bare(line));
    let [place, severity, rest @ ..] = parts.as_slice() else {
        return None;
    };
    let (path, number) = review_gate::report::place(place)?;
    let severity = severity.trim().trim_matches(['`', '*', '_']);
    if severity.is_empty() || severity.contains(' ') {
        return None;
    }

    Some(Finding {
        path,
        line: number,
        severity: severity.to_lowercase(),
        text: rest.join(" — ").trim().to_owned(),
        raw: line.trim().to_owned(),
    })
}

/// A generalist's weighing as its run log gives it: each weighing line
/// it stated in a message before its last in the strict form
/// [`strict`] reads, each once and in order, then its final answer's
/// lines, read leniently so the review names a line it cannot read. A
/// line at a place, a finding or a dropped one, supersedes every line
/// stated before it, in a message or the final answer, that is the same
/// finding ([`identity`]): the last statement wins, so a draft finding
/// can be dropped or revised later, and a finding at the same place
/// from another source stays. One statement is not undone that way: a
/// `nit` never supersedes a `blocking` finding, which stands beside it
/// until a dropped line withdraws it, so a second, lesser point at a
/// place costs the review no blocking finding. A run that was cut off before its final answer
/// has the lines it stated and no more, so the review reads what was
/// paid for.
#[must_use]
pub fn weighing(texts: &[String], answer: &str) -> String {
    let said: Vec<&str> = answer.lines().collect();
    let mut out: Vec<&str> = Vec::new();
    for line in texts.iter().flat_map(|t| t.lines()).map(str::trim) {
        let again = said.iter().any(|s| s.trim() == line) || out.contains(&line);
        if strict(line) && !again {
            settle(&mut out, line);
        }
    }
    for line in said {
        settle(&mut out, line);
    }

    out.join("\n")
}

/// Whether `line`, in a message before a generalist's final answer, is
/// a weighing line in the strict form: a finding whose severity is one
/// of [`SEVERITIES`], `dropped — path:line — …`, `none — …`, or a line
/// shaped as a finding the review cannot read that starts with a
/// path-like word ([`placed`]). Working notes, `docs/x.md:12 — verified
/// — …` or `Dropped, since …`, are narration, not a weighing.
#[must_use]
pub fn strict(line: &str) -> bool {
    let severe = finding(line).is_some_and(|f| SEVERITIES.contains(&f.severity.as_str()));
    let parts = split_dashes(bare(line));
    let drops = match parts.as_slice() {
        [first, place, _, ..] => {
            first
                .trim()
                .trim_end_matches(['*', '_', '`'])
                .eq_ignore_ascii_case(DROPPED)
                && review_gate::report::place(place).is_some()
        }
        _ => false,
    };

    severe || drops || nothing(line) || (unread(line) && placed(line))
}

/// Adds `line` to `out`, first removing each line there that is the
/// same finding, save that a `nit` removes no `blocking` finding: the
/// blocking finding stands beside it until a dropped line, or a later
/// blocking one, takes its place.
fn settle<'a>(out: &mut Vec<&'a str>, line: &'a str) {
    if let Some(id) = identity(line) {
        let nit = severity_is(line, NIT);
        out.retain(|l| identity(l).as_ref() != Some(&id) || (nit && severity_is(l, BLOCKING)));
    }
    out.push(line);
}

/// Whether `line` reads as a finding of `severity`.
fn severity_is(line: &str, severity: &str) -> bool {
    finding(line).is_some_and(|f| f.severity == severity)
}

/// Which finding a generalist's finding or dropped line is about: its
/// place and the source it names ([`source_of`]). Two lines at one
/// place that name different sources, or one a source and one none, are
/// different findings, so a later line never erases another source's
/// finding; none for a line at no place.
#[must_use]
pub fn identity(line: &str) -> Option<(String, usize, Option<String>)> {
    let (path, number) = place_of(line)?;

    Some((path, number, source_of(line)))
}

/// The source a generalist's finding or dropped line names: the last
/// of four parts or more, markup aside and lowercased; none for a
/// shorter line or one at no place.
#[must_use]
pub fn source_of(line: &str) -> Option<String> {
    place_of(line)?;
    let parts = split_dashes(bare(line));
    if parts.len() < 4 {
        return None;
    }
    parts.last().map(|part| {
        part.trim()
            .trim_matches(['`', '*', '_', '.'])
            .to_lowercase()
    })
}

/// The place, path and line, a generalist's finding or dropped line is
/// at: a finding's own, or the part after a leading `dropped —`; none
/// for any other line.
#[must_use]
pub fn place_of(line: &str) -> Option<(String, usize)> {
    if let Some(f) = finding(line) {
        return Some((f.path, f.line));
    }
    if !dropped(line) {
        return None;
    }
    split_dashes(bare(line))
        .get(1)
        .and_then(|part| review_gate::report::place(part))
}

/// Whether `line` starts with a path-like word: its first part, markup
/// aside, is one word holding a `/`, a `.` or a `:`.
#[must_use]
pub fn placed(line: &str) -> bool {
    split_dashes(bare(line)).first().is_some_and(|part| {
        let word = part.trim().trim_matches(['`', '*', '_']);
        !word.is_empty() && !word.contains(char::is_whitespace) && word.contains(['/', '.', ':'])
    })
}

/// The severity of a finding that blocks.
pub const BLOCKING: &str = "blocking";
/// The severity of a finding that does not.
pub const NIT: &str = "nit";
/// The severities a generalist's finding gives.
pub const SEVERITIES: [&str; 2] = [BLOCKING, NIT];

/// Whether `line` is a generalist's finding of a severity none of
/// [`SEVERITIES`], and no dropped line: the review reads it as
/// blocking, the safe side, and stores no answer that holds one
/// (ENG-41).
#[must_use]
pub fn other_severity(line: &str) -> bool {
    !dropped(line) && finding(line).is_some_and(|f| !SEVERITIES.contains(&f.severity.as_str()))
}

/// Whether `line` is a generalist's finding the review cannot read: a
/// part after its first is a severity of [`SEVERITIES`] alone, markup
/// aside, yet the line reads as no finding and no dropped one, its
/// place unreadable. Such a line is never left out as prose.
#[must_use]
pub fn unread(line: &str) -> bool {
    let shaped = split_dashes(bare(line)).iter().skip(1).any(|part| {
        let word = part.trim().trim_matches(['`', '*', '_']);
        SEVERITIES.iter().any(|s| s.eq_ignore_ascii_case(word))
    });

    shaped && finding(line).is_none() && !dropped(line)
}

#[cfg(test)]
mod tests;
