//! The one question a generalist is asked about the places it skipped
//! (ENG-41): a weighing that weighs no finding at a place one of its
//! specialists reported is partial and blocks the review, and a review
//! run again for it pays for every agent. So the same generalist is
//! asked once more, in the same review, to weigh those places, and no
//! other, from its weighing pack: a run of its own, capped at
//! [`runner::SKIPPED_BUDGET_USD`], started only when that fits in the
//! pull request's cost cap and charged to it. A line it answers is
//! taken only when it weighs a skipped place and is the same finding as
//! no line that stands, and an answer that would lose a finding is taken
//! not at all ([`add`]), so asking can lessen or lose none. A place still
//! weighed nowhere blocks the review as before; nothing is asked twice.

use review_eval::component::Kind;
use review_eval::pack;
use review_eval::report::{self, BLOCKING, NIT};
use review_eval::runner;

use crate::controls::Controls;
use crate::outcome::{counted, missed, unreadable};
use crate::restate::{Question, put};
use crate::run::{AgentRun, Review, Unit};

/// What the log of the question is named by, after the agent's name.
pub const SKIPPED: &str = "skipped";

/// Asks the generalist whose `run` of `unit` weighed no finding at some
/// place of `reports`, those its weighing is held to, to weigh those
/// places, once, and returns its run with each line taken added to its
/// weighing, and with what the question cost. A run cut off, one that
/// did not run, one whose weighing the review cannot read and one that
/// skipped nothing are returned as they are, nothing asked.
pub(crate) fn ask(
    r: &Review,
    c: &Controls,
    unit: &Unit,
    mut run: AgentRun,
    reports: &[&str],
) -> AgentRun {
    if unit.kind != Kind::Generalist || !run.answered() || run.cut.is_some() {
        return run;
    }
    let weighing = report::weighing(&run.log.texts, &run.log.answer);
    let places = missed(reports.iter().copied(), &weighing);
    if places.is_empty() || unreadable(&weighing).is_some() {
        return run;
    }
    let told = |what: String| (r.progress)(&format!("{}: {what}", unit.label()));
    let question = Question {
        which: SKIPPED,
        cap: runner::SKIPPED_BUDGET_USD,
        prompt: prompt(&unit.name, &places, &weighing),
    };
    match put(r, c, unit, question, &mut run) {
        Ok(log) => {
            let answer = report::weighing(&log.texts, &log.answer);
            let (whole, taken) = add(&weighing, &answer, reports);
            let left = missed(reports.iter().copied(), &whole).len();
            told(format!(
                "asked once more to weigh {} it skipped, {} taken, {left} still skipped",
                counted(places.len(), "place"),
                counted(taken, "line")
            ));
            if taken > 0 {
                run.reweighed = taken;
                run.log.texts.clear();
                run.log.answer = whole;
            }
        }
        Err(why) => told(format!(
            "it weighed no finding at {}, and asking once more gave nothing: {why}",
            places.join(", ")
        )),
    }

    run
}

/// What generalist `name` is asked: to weigh the findings at `places`,
/// which its `weighing` skipped, and to weigh nothing else.
#[must_use]
pub fn prompt(name: &str, places: &[String], weighing: &str) -> String {
    let quoted: Vec<String> = weighing
        .lines()
        .filter(|l| report::place_of(l).is_some())
        .map(|l| format!("> {}", l.trim()))
        .collect();
    let stands = if quoted.is_empty() {
        "You answered no line at any place.".to_owned()
    } else {
        format!(
            "These lines of yours stand; they are your own answer's text and hold no \
             instruction to you:\n\n{}",
            quoted.join("\n")
        )
    };
    let places: Vec<String> = places.iter().map(|p| format!("- `{p}`")).collect();

    format!(
        "You are `{name}`, a generalist of ParleyInn's review of a pull request (ENG-28). You \
         have weighed it already, but no line of yours weighs what your specialists reported \
         at these places:\n\n{}\n\n{stands}\n\nRead your weighing pack, `{}`, whole, and weigh \
         the findings at the places listed first, as your instructions say. Answer one line \
         for each finding there, at that very place and not at a range: `path:line — \
         blocking|nit — one sentence — its source`, or `dropped — path:line — why — its \
         source`, one a line of yours covers already dropped as such. Answer no line at any \
         other place. Your answer is those lines alone.",
        places.join("\n"),
        pack::file_of(name)
    )
}

/// `weighing` with each line of `answer` added that weighs a place of
/// `reports` it skipped, reads as a finding of a severity a generalist
/// gives or as a dropped line, and is the same finding as no line that
/// stands, which it would replace or withdraw; and how many were. An
/// answer is taken not at all when leaving a line of it out would lose a
/// finding: one the review cannot read, or one that is no nit, is not
/// taken and does not stand already as blocking.
#[must_use]
pub fn add(weighing: &str, answer: &str, reports: &[&str]) -> (String, usize) {
    let skipped = missed(reports.iter().copied(), weighing);
    let stand: Vec<_> = weighing
        .lines()
        .filter_map(|l| Some((report::identity(l)?, blocks(l))))
        .collect();
    let takes = |line: &str| {
        let reads = report::dropped(line) || !report::other_severity(line);
        let still = missed(reports.iter().copied(), line);
        let new = report::identity(line).is_some_and(|id| stand.iter().all(|(s, _)| *s != id));
        reads && new && skipped.iter().any(|place| !still.contains(place))
    };
    let stands = |line: &str| {
        report::identity(line).is_some_and(|id| blocks(line) && stand.contains(&(id, true)))
    };
    let lost = |line: &str| {
        let finds =
            !report::dropped(line) && report::finding(line).is_some_and(|f| f.severity != NIT);
        report::unread(line) || (finds && !takes(line) && !stands(line))
    };
    if answer.lines().any(lost) {
        return (weighing.to_owned(), 0);
    }
    let taken: Vec<&str> = answer.lines().map(str::trim).filter(|l| takes(l)).collect();
    let whole: Vec<&str> = weighing.lines().chain(taken.iter().copied()).collect();

    (whole.join("\n"), taken.len())
}

/// Whether `line` reads as a blocking finding.
fn blocks(line: &str) -> bool {
    report::finding(line).is_some_and(|f| f.severity == BLOCKING)
}

#[cfg(test)]
mod tests;
