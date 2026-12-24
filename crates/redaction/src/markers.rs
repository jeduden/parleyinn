//! A text written with the marker of each match in its place (SEC-08): at
//! once when it is held whole, a piece at a time when it is not (SEC-05).

use serde_json::Value;

use crate::rule::RedactionRule;
use crate::rule_names::RuleNames;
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
        rules: &mut RuleNames,
    ) {
        let base = self.at;
        let past = base + text.len() as u64;
        let part = |from: u64, to: u64| &text[index(from - base)..index(to - base)];
        while let Some((next, left)) = self.left.split_first().filter(|(m, _)| m.start < past) {
            put(part(self.at, next.start), decoded, out);
            put_marker(self.rules[next.rule].name(), out, rules);
            self.at = next.end;
            self.left = left;
        }
        if self.at < past {
            put(part(self.at, past), decoded, out);
            self.at = past;
        }
    }
}

/// Writes `text` to `out`, escaped as inside a JSON string when it is
/// `decoded` from one.
pub(crate) fn put(text: &str, decoded: bool, out: &mut String) {
    if decoded {
        let quoted = Value::from(text).to_string();
        out.push_str(&quoted[1..quoted.len() - 1]);
    } else {
        out.push_str(text);
    }
}

/// Writes the marker of the rule `name` to `out`, and `name` to `rules`.
pub(crate) fn put_marker(name: &str, out: &mut String, rules: &mut RuleNames) {
    out.push_str("[REDACTED:");
    out.push_str(name);
    out.push(']');
    rules.push(name);
}

#[cfg(test)]
mod tests;
