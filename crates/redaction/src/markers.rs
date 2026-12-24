//! A text written with the marker of each match in its place (SEC-08): at
//! once when it is held whole, a piece at a time when it is not (SEC-05).

use std::borrow::Cow;

use serde_json::Value;

use crate::rule::RedactionRule;
use crate::{Match, index};

/// The markers of the matches in one text, on their way to being written.
pub(crate) struct Markers<'m> {
    rules: &'m [RedactionRule],
    /// The matches whose markers are not written yet, in order.
    left: &'m [Match],
    /// The text's offset it is written up to.
    at: u64,
}

impl<'m> Markers<'m> {
    /// For the matches `found`, in order and none overlapping another,
    /// under `rules`.
    pub(crate) fn new(rules: &'m [RedactionRule], found: &'m [Match]) -> Self {
        Self {
            rules,
            left: found,
            at: 0,
        }
    }

    /// The text's offset it is written up to: past the end of what was
    /// taken when a match ends there.
    pub(crate) fn at(&self) -> u64 {
        self.at
    }

    /// Writes `text`, which starts at [`Self::at`], to `out`: each match
    /// that starts in it as its marker, whose rule goes to `rules`, and what
    /// stands around them, escaped when it is `decoded` from a JSON string.
    pub(crate) fn write(
        &mut self,
        text: &str,
        decoded: bool,
        out: &mut String,
        rules: &mut Vec<String>,
    ) {
        let base = self.at;
        let past = base + text.len() as u64;
        let part = |from: u64, to: u64| &text[index(from - base)..index(to - base)];
        while let Some((next, left)) = self.left.split_first().filter(|(m, _)| m.start < past) {
            out.push_str(&escaped(part(self.at, next.start), decoded));
            let name = self.rules[next.rule].name();
            out.push_str(&format!("[REDACTED:{name}]"));
            rules.push(name.to_owned());
            self.at = next.end;
            self.left = left;
        }
        if self.at < past {
            out.push_str(&escaped(part(self.at, past), decoded));
            self.at = past;
        }
    }
}

/// `text`, escaped as inside a JSON string when it is `decoded` from one.
fn escaped(text: &str, decoded: bool) -> Cow<'_, str> {
    if !decoded {
        return Cow::Borrowed(text);
    }
    let mut quoted = Value::from(text).to_string();
    quoted.pop();
    quoted.remove(0);

    Cow::Owned(quoted)
}

#[cfg(test)]
mod tests;
