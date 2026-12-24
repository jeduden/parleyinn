//! Redaction before anything is written (SEC-08). A [`Redactor`] holds
//! the maintained redaction rule set, the harness account identifiers
//! learnt from a transcript, and the principal's redaction patterns
//! (`redaction.extra_patterns`). Every byte range one of them matches
//! is replaced by `[REDACTED:<rule>]`, which names the rule and carries
//! nothing derived from the secret. Ranges that overlap merge into one
//! marker, so no part of a secret two rules both match survives. A line
//! too long to hold is redacted a piece at a time ([`stream`], SEC-05).

use std::fmt;

use regex_automata::meta::BuildError;
use serde_json::Value;

pub mod account;
mod find;
pub mod json_string;
mod markers;
pub mod rule;
pub mod stream;
mod walk;
mod windows;

use account::HarnessAccountIdentifiers;
use markers::Markers;
use rule::{RedactionRule, rule_set};

/// Why a pattern does not compile, or compiles past the size limit.
pub type PatternError = Box<BuildError>;

/// The rule name of the principal's `n`th redaction pattern, from 1.
#[must_use]
pub fn extra_pattern(n: usize) -> String {
    format!("extra_pattern_{n}")
}

/// A principal's redaction pattern that does not compile, or compiles
/// past the size limit: refused, while every other rule still applies.
#[derive(Debug, Clone)]
pub struct PatternRefused {
    /// The rule name it would have had.
    pub rule: String,
    pub source: PatternError,
}

impl fmt::Display for PatternRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "redaction pattern {} refused", self.rule)
    }
}

impl std::error::Error for PatternRefused {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Text with its secrets replaced, and the rule of each replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted {
    pub text: String,
    /// One rule name per marker, in the order they appear.
    pub rules: Vec<String>,
    /// Whether the redaction scan limit was reached: `text` is then
    /// [`SCAN_LIMIT_MARKER`] and nothing of the redacted text, for no
    /// rule matched it. The caller counts it (I6).
    pub limited: bool,
}

/// What stands for a text whose redaction reached the scan limit.
pub const SCAN_LIMIT_MARKER: &str = "[REDACTED:redaction_scan_limit]";

/// How many times the length of a text its scans may read together.
const SCAN_LIMIT_FACTOR: u64 = 8;

/// A match in a text: where it starts, its rule and where it ends, sorted
/// by where they start and then by rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Match {
    start: u64,
    rule: usize,
    end: u64,
}

impl Match {
    /// Takes in `next`, which is sorted after it, when the two overlap:
    /// the first keeps its rule. Whether it did.
    fn merges(&mut self, next: Self) -> bool {
        let overlaps = next.start < self.end;
        if overlaps {
            self.end = self.end.max(next.end);
        }

        overlaps
    }
}

/// `at` as an index, past every end when it is none.
fn index(at: u64) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

/// `redacted` with its text written as a JSON string.
fn quoted(redacted: Redacted) -> Redacted {
    Redacted {
        text: Value::String(redacted.text.clone()).to_string(),
        ..redacted
    }
}

/// The result of a text that reached the redaction scan limit.
fn limited() -> Redacted {
    Redacted {
        text: SCAN_LIMIT_MARKER.to_owned(),
        rules: Vec::new(),
        limited: true,
    }
}

/// The rules redaction applies.
#[derive(Debug, Clone)]
pub struct Redactor {
    rules: Vec<RedactionRule>,
}

impl Redactor {
    /// The rule set and the principal's redaction patterns, with each
    /// pattern that is refused.
    ///
    /// # Errors
    ///
    /// Fails when the rule set does not compile, which its unit test
    /// rules out.
    pub fn new(extra_patterns: &[String]) -> Result<(Self, Vec<PatternRefused>), PatternError> {
        let mut rules = rule_set()?;
        let mut refused = Vec::new();
        for (n, pattern) in (1..).zip(extra_patterns) {
            let rule = extra_pattern(n);
            match RedactionRule::new(&rule, pattern) {
                Ok(r) => rules.push(r),
                Err(source) => refused.push(PatternRefused { rule, source }),
            }
        }

        Ok((Self { rules }, refused))
    }

    /// This redactor with the harness account identifiers' rules ahead
    /// of the principal's redaction patterns.
    ///
    /// # Errors
    ///
    /// Fails when an identifier is too long to compile.
    pub fn with_identifiers(&self, ids: &HarnessAccountIdentifiers) -> Result<Self, PatternError> {
        let set = rule::RULE_SET.len().min(self.rules.len());
        let mut rules = self.rules[..set].to_vec();
        rules.extend(ids.rules()?);
        rules.extend_from_slice(&self.rules[set..]);

        Ok(Self { rules })
    }

    /// `text` with every match replaced: each that [`Self::find`] finds,
    /// then written once. The scans together read at most
    /// `SCAN_LIMIT_FACTOR` times the text, so a chain where every
    /// match uncovers only the next stays linear (I9). Past that limit
    /// nothing of the text is written: the result is
    /// [`SCAN_LIMIT_MARKER`], with [`Redacted::limited`] set (I1's
    /// exception is for secrets, so the caller counts what it holds
    /// back, I6).
    ///
    /// How many matches it may hold has no limit: SEC-05 lets a string of
    /// up to 6 MiB be held whole, several times over (ADR-2612231630), and
    /// limits only what a longer one takes, which [`find`] searches. A
    /// limit here would replace a whole text that SEC-08 lets be written.
    ///
    /// `REDACTION_RULE_SET_VERSION` stays as it is: it names the
    /// patterns, which this leaves alone, and a text the rescans
    /// change is one the patterns already matched under the same rule
    /// names, so the record's rule names still say which rules ran.
    #[must_use]
    pub fn redact_text(&self, text: &str) -> Redacted {
        let mut allowance = (text.len() as u64).saturating_mul(SCAN_LIMIT_FACTOR);
        let mut found = Vec::new();
        let all = (usize::MAX, &mut found);
        if self.find(text, 0, &mut allowance, all).is_none() {
            return limited();
        }
        found.sort_unstable();
        let mut out = Redacted {
            text: String::with_capacity(text.len()),
            rules: Vec::new(),
            limited: false,
        };
        Markers::new(&self.rules, &found).write(text, false, &mut out.text, &mut out.rules);

        out
    }

    /// Adds every match in `text`, whose offset is `base`, to `found`, in no
    /// order. Each stretch between two is scanned again on its own, because
    /// the match was what kept a secret beside it from matching (a key's
    /// word boundary hidden by a principal's pattern after it). A match is
    /// never scanned again, and each rescan is of strictly less text, so
    /// it settles. Every scan takes the text it reads off `allowance`; none
    /// when that is not enough, or when `found` would hold more than `most`.
    ///
    /// A scan's own matches are held before they are counted. Of a stretch
    /// between two matches they are few: no rule matched a byte of it in
    /// the text around it, so each can match only at its two ends.
    fn find(
        &self,
        text: &str,
        base: u64,
        allowance: &mut u64,
        (most, found): (usize, &mut Vec<Match>),
    ) -> Option<()> {
        let mut parts = vec![(text, base)];
        while let Some((part, base)) = parts.pop() {
            if part.is_empty() {
                continue;
            }
            *allowance = allowance.checked_sub(part.len() as u64)?;
            let matches = self.matches(part, base);
            if found.len() + matches.len() > most {
                return None;
            }
            let mut before = part;
            for m in matches.iter().rev() {
                parts.push((&before[index(m.end - base)..], m.end));
                before = &before[..index(m.start - base)];
            }
            if !matches.is_empty() {
                parts.push((before, base));
            }
            found.extend(matches);
        }

        Some(())
    }

    /// One scan of `text`, whose offset is `base`: the matches of every rule,
    /// merged, in order.
    fn matches(&self, text: &str, base: u64) -> Vec<Match> {
        let rules = self.rules.iter().enumerate();
        let mut matches: Vec<Match> = rules
            .flat_map(|(rule, r)| {
                r.spans(text, 0, text.len()).map(move |(start, end)| Match {
                    start: base + start as u64,
                    rule,
                    end: base + end as u64,
                })
            })
            .collect();
        matches.sort_unstable();

        merged(matches)
    }

    /// A transcript line or hook input redacted. Each JSON string in
    /// it is decoded and redacted on its own, so neither an escape nor
    /// a key the parser would drop as a duplicate hides a secret, and a
    /// line that is no JSON is redacted all the same; the text between
    /// strings is redacted as it stands. Only a string that is redacted
    /// changes, written back as a JSON string; every other byte stays.
    #[must_use]
    pub fn redact_line(&self, line: &str) -> Redacted {
        let mut out = Redacted {
            text: String::with_capacity(line.len()),
            rules: Vec::new(),
            limited: false,
        };
        for piece in pieces(line) {
            let r = match piece {
                Piece::Between(text) => self.redact_text(text),
                Piece::String(literal) => self.redact_literal(literal),
            };
            out.text.push_str(&r.text);
            out.rules.extend(r.rules);
            out.limited |= r.limited;
        }

        out
    }

    /// One JSON string literal, quotes included, redacted: decoded when
    /// it decodes, else as it stands.
    fn redact_literal(&self, literal: &str) -> Redacted {
        let Ok(decoded) = serde_json::from_str::<String>(literal) else {
            let r = self.redact_text(literal);
            return if r.limited { quoted(r) } else { r };
        };
        let r = self.redact_text(&decoded);
        if r.limited {
            return quoted(r);
        }
        if r.rules.is_empty() {
            return Redacted {
                text: literal.to_owned(),
                ..r
            };
        }

        quoted(r)
    }
}

/// A piece of a line: a JSON string literal, quotes included, or the
/// text between two.
#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    Between(&'a str),
    String(&'a str),
}

/// `line` cut into its string literals and the text between them; a
/// literal left open runs to the end of the line.
fn pieces(line: &str) -> Vec<Piece<'_>> {
    let bytes = line.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(open) = line[at..].find('"').map(|i| at + i) {
        if open > at {
            out.push(Piece::Between(&line[at..open]));
        }
        let close = literal_end(bytes, open + 1);
        out.push(Piece::String(&line[open..close]));
        at = close;
    }
    if at < line.len() {
        out.push(Piece::Between(&line[at..]));
    }

    out
}

/// The index past the quote that closes the literal whose content
/// starts at `from`, or the line's end when none does.
fn literal_end(bytes: &[u8], from: usize) -> usize {
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }

    bytes.len()
}

/// Sorted matches with each run of overlapping ones merged into the
/// first, which keeps its rule.
fn merged(matches: Vec<Match>) -> Vec<Match> {
    let mut out: Vec<Match> = Vec::with_capacity(matches.len());
    for next in matches {
        if !out.last_mut().is_some_and(|last| last.merges(next)) {
            out.push(next);
        }
    }

    out
}

#[cfg(test)]
mod tests;
