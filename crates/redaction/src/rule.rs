//! The maintained redaction rule set (SEC-08): one named pattern per
//! common secret format, versioned so the record can say which rules
//! a redaction ran under. A change to a pattern, or a rule added or
//! taken away, raises [`REDACTION_RULE_SET_VERSION`].

use std::sync::OnceLock;

use regex::{Regex, RegexBuilder};

/// The version of [`RULE_SET`].
pub const REDACTION_RULE_SET_VERSION: u32 = 1;

/// The most a pattern may compile to, in bytes: `regex`'s own default,
/// stated so a principal's redaction pattern can never raise it.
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
    regex: Regex,
    /// The pattern held to the start of a text, built when a chunked
    /// scan first asks.
    anchored: OnceLock<Option<Regex>>,
}

impl RedactionRule {
    /// The rule `name` over `pattern`, within the size limit.
    ///
    /// # Errors
    ///
    /// Fails when `pattern` does not compile or exceeds the limit.
    pub fn new(name: &str, pattern: &str) -> Result<Self, regex::Error> {
        let regex = compile(pattern)?;

        Ok(Self {
            name: name.to_owned(),
            regex,
            anchored: OnceLock::new(),
        })
    }

    /// The rule matching `literal` in any case, wherever it appears.
    ///
    /// # Errors
    ///
    /// Fails when the escaped literal exceeds the size limit.
    pub fn literal(name: &str, literal: &str) -> Result<Self, regex::Error> {
        Self::new(name, &format!("(?i){}", regex::escape(literal)))
    }

    /// Its name, which its marker carries.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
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
            let (start, end) = self.next_span(text, at)?;
            at = end;
            Some((start, end))
        })
    }

    /// The first non-empty match in `text` from `from`.
    pub(crate) fn next_span(&self, text: &str, mut from: usize) -> Option<(usize, usize)> {
        loop {
            let found = self.regex.find_at(text, from)?;
            if !found.is_empty() {
                return Some((found.start(), found.end()));
            }
            from = found.end() + text.get(found.end()..)?.chars().next()?.len_utf8();
        }
    }

    /// The end of the non-empty match `text` starts with, if it has one.
    pub(crate) fn span_at_start(&self, text: &str) -> Option<usize> {
        let anchored = self
            .anchored
            .get_or_init(|| compile(&format!(r"\A(?:{})", self.regex.as_str())).ok());
        match anchored {
            Some(regex) => regex.find(text).map(|m| m.end()).filter(|end| *end > 0),
            // A pattern the anchor puts past the size limit is searched
            // as it is.
            None => self
                .next_span(text, 0)
                .filter(|(start, _)| *start == 0)
                .map(|(_, end)| end),
        }
    }
}

/// `pattern` compiled within the size limit.
fn compile(pattern: &str) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern)
        .size_limit(SIZE_LIMIT)
        .dfa_size_limit(SIZE_LIMIT)
        .build()
}

/// The rule set, compiled.
///
/// # Errors
///
/// Fails when a rule does not compile, which its unit test rules out.
pub fn rule_set() -> Result<Vec<RedactionRule>, regex::Error> {
    RULE_SET
        .iter()
        .map(|(name, pattern)| RedactionRule::new(name, pattern))
        .collect()
}

#[cfg(test)]
mod tests;
