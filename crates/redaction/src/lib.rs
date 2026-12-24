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

pub mod account;
mod find;
mod held;
pub mod json_string;
mod markers;
pub mod rule;
pub mod rule_names;
pub mod stream;
mod walk;
mod windows;

use account::HarnessAccountIdentifiers;
use held::Matches;
use markers::{put, put_marker};
use rule::{RedactionRule, rule_set};
use rule_names::RuleNames;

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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Redacted {
    pub text: String,
    /// One rule name per marker, in the order they appear.
    pub rules: RuleNames,
    /// Whether the redaction scan limit was reached: the text is then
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

    /// `text` with every match replaced: each that [`Matches`] gives, written
    /// as its marker at once, so what is held beside the result does not grow
    /// with how many there are. The scans together read at most
    /// `SCAN_LIMIT_FACTOR` times the text, so a chain where every
    /// match uncovers only the next stays linear (I9). Past that limit
    /// nothing of the text is written: the result is
    /// [`SCAN_LIMIT_MARKER`], with [`Redacted::limited`] set (I1's
    /// exception is for secrets, so the caller counts what it holds
    /// back, I6).
    ///
    /// `REDACTION_RULE_SET_VERSION` stays as it is: it names the
    /// patterns, which this leaves alone, and a text the rescans
    /// change is one the patterns already matched under the same rule
    /// names, so the record's rule names still say which rules ran.
    #[must_use]
    pub fn redact_text(&self, text: &str) -> Redacted {
        let mut out = Redacted::default();
        self.text_into(text, &mut out);

        out
    }

    /// Adds `text` redacted to `out`.
    fn text_into(&self, text: &str, out: &mut Redacted) {
        match self.marked(text, false, out) {
            Marked::Nothing => out.text.push_str(text),
            Marked::Whole => {}
            Marked::Limited => out.text.push_str(SCAN_LIMIT_MARKER),
        }
    }

    /// Adds `text` with every match replaced to `out`, escaped when it is
    /// `decoded` from a JSON string; nothing when it has none, or past the
    /// redaction scan limit, which it says in `out`.
    fn marked(&self, text: &str, decoded: bool, out: &mut Redacted) -> Marked {
        let mut allowance = (text.len() as u64).saturating_mul(SCAN_LIMIT_FACTOR);
        let (length, mut rules) = (out.text.len(), RuleNames::default());
        let mut at = 0;
        for found in Matches::new(&self.rules, text, 0, &mut allowance) {
            let Ok(found) = found else {
                out.text.truncate(length);
                out.limited = true;
                return Marked::Limited;
            };
            let name = self.rules[found.rule].name();
            put(&text[at..index(found.start)], decoded, &mut out.text);
            put_marker(name, &mut out.text, &mut rules);
            at = index(found.end);
        }
        if rules.is_empty() {
            return Marked::Nothing;
        }
        put(&text[at..], decoded, &mut out.text);
        out.rules.append(rules);

        Marked::Whole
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
            ..Redacted::default()
        };
        for piece in pieces(line) {
            match piece {
                Piece::Between(text) => self.text_into(text, &mut out),
                Piece::String(literal) => self.literal_into(literal, &mut out),
            }
        }

        out
    }

    /// Adds one JSON string literal, quotes included, redacted to `out`:
    /// decoded when it decodes, else as it stands.
    fn literal_into(&self, literal: &str, out: &mut Redacted) {
        let decoded = serde_json::from_str::<String>(literal).ok();
        let start = out.text.len();
        if decoded.is_some() {
            out.text.push('"');
        }
        let text = decoded.as_deref().unwrap_or(literal);
        match self.marked(text, decoded.is_some(), out) {
            Marked::Nothing => {
                out.text.truncate(start);
                out.text.push_str(literal);
            }
            Marked::Whole if decoded.is_some() => out.text.push('"'),
            Marked::Whole => {}
            Marked::Limited => {
                out.text.truncate(start);
                out.text.push_str(&format!("\"{SCAN_LIMIT_MARKER}\""));
            }
        }
    }
}

/// What [`Redactor::marked`] made of a text.
enum Marked {
    /// No rule matched it.
    Nothing,
    /// It is written whole, each match as its marker.
    Whole,
    /// It reached the redaction scan limit.
    Limited,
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
fn pieces(line: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = line.get(at..).filter(|rest| !rest.is_empty())?;
        let (piece, end) = match rest.find('"') {
            Some(0) => {
                let end = literal_end(line.as_bytes(), at + 1);
                (Piece::String(&line[at..end]), end)
            }
            open => {
                let end = open.map_or(line.len(), |open| at + open);
                (Piece::Between(&line[at..end]), end)
            }
        };
        at = end;

        Some(piece)
    })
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

#[cfg(test)]
mod tests;
