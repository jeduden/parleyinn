//! A line of a specialist's report the review could not read, kept at
//! the place it names for its generalist to weigh as it states (ENG-40):
//! `path:line — in no form: <the line as its specialist wrote it>`. A
//! reader of forms cannot tell a line that says all is well from one
//! that states a defect, and the generalist can, so such a line neither
//! blocks the review for its form alone nor is lost.

use super::{Line, NO_FORM};

/// A line the review could not read, kept at the place it names for
/// its generalist to weigh as it states ([`NO_FORM`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unformed {
    pub path: String,
    pub line: usize,
    /// The line, as its specialist wrote it.
    pub text: String,
}

/// `text`, a line the review could not read, kept at `path:number` for
/// its generalist to weigh ([`NO_FORM`]).
#[must_use]
pub fn no_form(path: &str, number: usize, text: &str) -> String {
    format!("{path}:{number} — {NO_FORM} {text}")
}

/// The line kept at `path:number` in no form: `said`, what follows
/// [`NO_FORM`], and `rest`, the parts after the dash after it, as one
/// line; one with nothing after the marker is in no form itself.
pub(super) fn read(path: String, number: usize, said: &str, rest: &[&str]) -> Line {
    let text = std::iter::once(said)
        .chain(rest.iter().map(|p| p.trim()))
        .collect::<Vec<_>>()
        .join(" — ");
    if text.is_empty() {
        return Line::Malformed;
    }

    Line::Unformed(Unformed {
        path,
        line: number,
        text,
    })
}

#[cfg(test)]
mod tests;
