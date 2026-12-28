//! The review outcome's summary: who ran of whom, what the generalists
//! kept, what was cut off, set aside or read off its form, who was not
//! reviewed and why, who was consulted, and each generalist's closing
//! sentence.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use review_eval::component::Kind;

use crate::plan::Plan;

/// What the summary counts.
pub(super) struct Counts<'a> {
    pub(super) plan: &'a Plan,
    pub(super) consulted: &'a BTreeSet<String>,
    /// The generalists' kept findings: blocking, then nits.
    pub(super) kept: (usize, usize),
    /// The specialists cut off that read their whole diff.
    pub(super) cut: usize,
    /// The generalists cut off, whose weighing is what their log states.
    pub(super) cut_generalists: usize,
    /// What the summary says of the lines set aside as no finding and
    /// of the findings read off their form.
    pub(super) ignored: String,
    /// The generalists' dropped lines off their form, each read as the
    /// dropped line it states
    /// ([`review_eval::report::dropped_off_form`]).
    pub(super) dropped_off_form: usize,
    /// The generalists' finding lines the review could not read, written
    /// again in form when asked once more ([`crate::restate`]).
    pub(super) restated: usize,
    /// The generalists' lines taken at places they skipped, when asked
    /// once more ([`crate::skipped`]).
    pub(super) weighed_late: usize,
}

/// The agents the summary names for what went wrong.
pub(super) struct Named<'a> {
    /// The agents that did not run.
    pub(super) silent: &'a [String],
    /// The specialists, or parts, that did not read their whole diff.
    pub(super) partial: &'a [String],
    /// The specialists, or parts, whose report holds a line that does
    /// not read.
    pub(super) unreadable: &'a [String],
    /// The specialists whose report the gate refuses.
    pub(super) refused: &'a [String],
    /// The generalists whose answer the review cannot read.
    pub(super) unread: &'a [String],
    /// Every agent or part not reviewed whole.
    pub(super) not_reviewed: &'a [String],
}

/// The summary: who ran of whom, what the generalists kept, how many
/// specialists were cut off with their whole diff read, how many
/// generalists were cut off, how many lines were set aside, how many of
/// the generalists' lines were read as the dropped line they state, how
/// many they wrote again in form or at places first skipped, who
/// did not run, who read part of their diff, whose report holds a line
/// that does not read or the gate refuses, whose answer the review
/// cannot read, who was consulted, and each generalist's closing
/// sentence.
pub(super) fn summary(counts: &Counts, named: &Named, closings: &[String]) -> String {
    let plan = counts.plan;
    let answered_of = |names: &[String]| {
        names
            .iter()
            .filter(|n| counts.consulted.contains(*n))
            .count()
    };
    let (specialists, generalists) = (plan.specialists(), plan.generalists());
    let mut s = if plan.dispatch.is_empty() {
        "The review bundle dispatched no agent.".to_owned()
    } else {
        format!(
            "{} of {} dispatched agents ran and their logs were read: {} of {} {} and {} of {} \
             {}. The generalists kept {} blocking and {} nit findings.",
            counts.consulted.len(),
            plan.agents().len(),
            answered_of(&specialists),
            specialists.len(),
            plural(Kind::Specialist, specialists.len()),
            answered_of(&generalists),
            generalists.len(),
            plural(Kind::Generalist, generalists.len()),
            counts.kept.0,
            counts.kept.1,
        )
    };
    if counts.cut > 0 {
        let _ = write!(
            s,
            " {} ended without a successful result, on a turn budget, a deadline, a cost cap \
             or an error, with every line of their diff read: what each one's log states is \
             its report.",
            counted(counts.cut, "specialist")
        );
    }
    if counts.cut_generalists > 0 {
        let _ = write!(
            s,
            " {} ended without a successful result, on a turn budget, a deadline, a cost cap \
             or an error: what each one's log states is its weighing.",
            counted(counts.cut_generalists, "generalist")
        );
    }
    s.push_str(&counts.ignored);
    s.push_str(&mended(counts));
    for (label, names) in [
        ("Did not run", named.silent),
        ("Read part of their diff", named.partial),
        (
            "Reports holding a line that does not read",
            named.unreadable,
        ),
        ("Reports the gate refuses", named.refused),
        ("Answers the review cannot read", named.unread),
        ("Not reviewed", named.not_reviewed),
    ] {
        if !names.is_empty() {
            let _ = write!(s, " {label}: {}.", names.join(", "));
        }
    }
    if !counts.consulted.is_empty() {
        let names: Vec<&str> = counts.consulted.iter().map(String::as_str).collect();
        let _ = write!(s, " Consulted: {}.", names.join(", "));
    }
    for line in closings {
        let _ = write!(s, " {line}");
    }

    s
}

/// What the summary says of the generalists' lines read as the dropped
/// line they state, of those written again in form and of those taken at
/// places first skipped; empty for none.
fn mended(counts: &Counts) -> String {
    [
        (
            "Read off its form, as the dropped line it states",
            counts.dropped_off_form,
        ),
        (
            "Written again in form when asked once more",
            counts.restated,
        ),
        (
            "Weighed at places first skipped when asked once more",
            counts.weighed_late,
        ),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(what, n)| {
        format!(
            " {what}: {} of the generalists' answers.",
            counted(n, "line")
        )
    })
    .collect()
}

/// `n` `word`s, said: `1 line`, `2 lines`.
pub(crate) fn counted(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// The word for `n` agents of `kind`.
pub(super) fn plural(kind: Kind, n: usize) -> String {
    let word = kind.word();
    if n == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}
