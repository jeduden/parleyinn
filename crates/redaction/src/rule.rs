//! The maintained redaction rule set (SEC-08): one named pattern per
//! common secret format, versioned so the record can say which rules
//! a redaction ran under. A change to a pattern, or a rule added or
//! taken away, raises [`REDACTION_RULE_SET_VERSION`].

use std::sync::{Arc, OnceLock};

use regex_automata::meta::Regex;
use regex_automata::{Anchored, Input};

use crate::PatternError;
use crate::walk::Program;

/// The version of [`RULE_SET`].
pub const REDACTION_RULE_SET_VERSION: u32 = 1;

/// The most a pattern may compile to, in bytes, stated so a principal's redaction pattern can never raise it.
const SIZE_LIMIT: usize = 10 * (1 << 20);

/// The rule set: each rule's name, which its marker carries, and its
/// pattern. Earlier rules win where two match the same text.
pub const RULE_SET: [(&str, &str); 9] = [
    (
        "private_key",
        r"-----BEGIN[A-Z ]{0,40}PRIVATE KEY-----(?s:.*?)(?:-----END[A-Z ]{0,40}PRIVATE KEY-----|\z)",
    ),
    ("aws_access_key", r"\b(?:AKIA|ASIA|ABIA|ACCA)[0-9A-Z]{16}\b"),
    (
        "github_token",
        r"\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{22,255})\b",
    ),
    ("anthropic_api_key", r"\bsk-ant-[A-Za-z0-9_\-]{20,}"),
    (
        "openai_api_key",
        r"\bsk-(?:proj|svcacct|admin)-[A-Za-z0-9_\-]{20,}|\bsk-[A-Za-z0-9]{20}T3BlbkFJ[A-Za-z0-9]{20}\b",
    ),
    ("slack_token", r"\bxox[abposr]-[A-Za-z0-9\-]{10,}"),
    ("google_api_key", r"\bAIza[0-9A-Za-z_\-]{35}"),
    ("stripe_key", r"\b(?:sk|rk)_(?:live|test)_[0-9A-Za-z]{16,}"),
    (
        "jwt",
        r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
    ),
];

/// One named redaction rule: what it matches is replaced by
/// `[REDACTED:<name>]`.
#[derive(Debug, Clone)]
pub struct RedactionRule {
    name: String,
    pattern: String,
    regex: Regex,
    /// What a long text is walked with, compiled when one first asks and
    /// shared by its clones; none when it does not compile, though the
    /// pattern did.
    program: Arc<OnceLock<Option<Program>>>,
}

impl RedactionRule {
    /// The rule `name` over `pattern`, within the size limit.
    ///
    /// # Errors
    ///
    /// Fails when `pattern` does not compile or exceeds the limit.
    pub fn new(name: &str, pattern: &str) -> Result<Self, PatternError> {
        let config = Regex::config()
            .nfa_size_limit(Some(SIZE_LIMIT))
            .hybrid_cache_capacity(SIZE_LIMIT);
        let regex = Regex::builder()
            .configure(config)
            .build(pattern)
            .map_err(Box::new)?;

        Ok(Self {
            name: name.to_owned(),
            pattern: pattern.to_owned(),
            regex,
            program: Arc::default(),
        })
    }

    /// The rule matching `literal` in any case, wherever it appears.
    ///
    /// # Errors
    ///
    /// Fails when the escaped literal exceeds the size limit.
    pub fn literal(name: &str, literal: &str) -> Result<Self, PatternError> {
        Self::new(name, &format!("(?i){}", escaped(literal)))
    }

    /// Its name, which its marker carries.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What a long text is walked with for it.
    pub(crate) fn program(&self) -> Option<&Program> {
        self.program
            .get_or_init(|| Program::new(&self.pattern, SIZE_LIMIT))
            .as_ref()
    }

    /// The byte ranges it matches in `text` from `from`, in order, the
    /// text before `from` read only as what stands before them; empty
    /// matches left out.
    pub(crate) fn spans<'a>(
        &'a self,
        text: &'a str,
        from: usize,
    ) -> impl Iterator<Item = (usize, usize)> + 'a {
        let mut at = from;
        std::iter::from_fn(move || {
            let (start, end) = self.next_span(text, at, text.len())?;
            at = end;
            Some((start, end))
        })
    }

    /// The first non-empty match in `text` from `from` that ends by `to`,
    /// what lies past `to` read only as what follows it.
    pub(crate) fn next_span(
        &self,
        text: &str,
        mut from: usize,
        to: usize,
    ) -> Option<(usize, usize)> {
        while from <= to {
            let ahead = Input::new(text).span(from..to);
            let found = self.regex.search(&ahead)?;
            if !found.is_empty() {
                return Some((found.start(), found.end()));
            }
            from = found.end() + text.get(found.end()..)?.chars().next()?.len_utf8();
        }

        None
    }

    /// The end of the non-empty match `text` starts with, if it has one
    /// that ends by `to`.
    pub(crate) fn span_at_start(&self, text: &str, to: usize) -> Option<usize> {
        let start = Input::new(text).span(0..to).anchored(Anchored::Yes);

        self.regex
            .search(&start)
            .map(|found| found.end())
            .filter(|end| *end > 0)
    }
}

/// The pattern that matches `literal` alone: each ASCII punctuation
/// character escaped, but `<` and `>`, which mean themselves and are word
/// boundaries escaped.
fn escaped(literal: &str) -> String {
    let mut out = String::with_capacity(literal.len());
    for c in literal.chars() {
        if c.is_ascii_punctuation() && !matches!(c, '<' | '>') {
            out.push('\\');
        }
        out.push(c);
    }

    out
}

/// The rule set, compiled.
///
/// # Errors
///
/// Fails when a rule does not compile, which its unit test rules out.
pub fn rule_set() -> Result<Vec<RedactionRule>, PatternError> {
    RULE_SET
        .iter()
        .map(|(name, pattern)| RedactionRule::new(name, pattern))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
