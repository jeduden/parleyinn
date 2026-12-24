//! Every match in a text held whole, one at a time and in order, so that
//! what is held does not grow with how many there are (SEC-05, I9).
//!
//! The text is scanned, then each stretch between two of the matches found
//! as a text of its own, because the match was what kept a secret beside it
//! from matching (a key's word boundary hidden by a principal's pattern
//! after it). A match is never scanned again, and each stretch is strictly
//! less text, so it settles. A stretch is scanned as soon as the match after
//! it is known, before that match is given.

use crate::rule::RedactionRule;
use crate::stream::Halt;
use crate::{Match, index};

/// The search for every match of `rules` in a text. It gives each in order,
/// none overlapping another, or halts at the redaction scan limit: every
/// scan takes the text it reads off `allowance`.
pub(crate) struct Matches<'a> {
    rules: &'a [RedactionRule],
    allowance: &'a mut u64,
    /// What is left to give, the last first.
    left: Vec<Left<'a>>,
}

enum Left<'a> {
    /// A text to be scanned, and its offset.
    Text(&'a str, u64),
    /// The rest of a scan.
    Scan(Scan<'a>),
    /// A match whose stretch before it was scanned.
    Match(Match),
}

impl<'a> Matches<'a> {
    /// In `text`, whose offset is `base`.
    pub(crate) fn new(
        rules: &'a [RedactionRule],
        text: &'a str,
        base: u64,
        allowance: &'a mut u64,
    ) -> Self {
        Self {
            rules,
            allowance,
            left: vec![Left::Text(text, base)],
        }
    }

    /// Goes on with `scan`: the stretch before its next match comes first,
    /// then the match, then the rest of it. What follows its last match is a
    /// stretch too, but a text without a match is done.
    fn go_on(&mut self, mut scan: Scan<'a>) {
        if let Some(next) = scan.next_merged(self.rules) {
            let before = scan.stretch(next.start);
            scan.cut = Some(next.end);
            self.left.push(Left::Scan(scan));
            self.left.push(Left::Match(next));
            self.left.push(before);
        } else if scan.cut.is_some() {
            self.left.push(scan.stretch(scan.past()));
        }
    }
}

impl Iterator for Matches<'_> {
    type Item = Result<Match, Halt>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.left.pop()? {
                Left::Match(found) => return Some(Ok(found)),
                Left::Text("", _) => {}
                Left::Text(text, base) => {
                    let Some(rest) = self.allowance.checked_sub(text.len() as u64) else {
                        self.left.clear();
                        return Some(Err(Halt::Limited));
                    };
                    *self.allowance = rest;
                    self.go_on(Scan::new(self.rules, text, base));
                }
                Left::Scan(scan) => self.go_on(scan),
            }
        }
    }
}

/// One scan of a text for the matches of every rule.
struct Scan<'a> {
    text: &'a str,
    base: u64,
    /// The next match of each rule that has one.
    nexts: Vec<Match>,
    /// Where the last match given ends.
    cut: Option<u64>,
}

impl<'a> Scan<'a> {
    fn new(rules: &[RedactionRule], text: &'a str, base: u64) -> Self {
        let mut scan = Self {
            text,
            base,
            nexts: Vec::new(),
            cut: None,
        };
        for rule in 0..rules.len() {
            let first = scan.search(rules, rule, base);
            scan.nexts.extend(first);
        }

        scan
    }

    /// The offset past its text.
    fn past(&self) -> u64 {
        self.base + self.text.len() as u64
    }

    /// The first match of the rule at `rule` from the offset `from`.
    fn search(&self, rules: &[RedactionRule], rule: usize, from: u64) -> Option<Match> {
        let from = index(from - self.base);
        let (start, end) = rules[rule].spans(self.text, from, self.text.len()).next()?;

        Some(Match {
            start: self.base + start as u64,
            rule,
            end: self.base + end as u64,
        })
    }

    /// The next match in order, with each that overlaps it merged into it.
    fn next_merged(&mut self, rules: &[RedactionRule]) -> Option<Match> {
        let mut found = self.take_first(rules, None)?;
        while let Some(next) = self.take_first(rules, Some(found.end)) {
            found.merges(next);
        }

        Some(found)
    }

    /// Takes the first of the rules' next matches, if it starts before the
    /// offset `before`, and searches for the one after it.
    fn take_first(&mut self, rules: &[RedactionRule], before: Option<u64>) -> Option<Match> {
        let (at, first) = self.nexts.iter().copied().enumerate().min_by_key(|n| n.1)?;
        if before.is_some_and(|before| first.start >= before) {
            return None;
        }
        match self.search(rules, first.rule, first.end) {
            Some(next) => self.nexts[at] = next,
            None => drop(self.nexts.swap_remove(at)),
        }

        Some(first)
    }

    /// The stretch from the last match given up to the offset `to`.
    fn stretch(&self, to: u64) -> Left<'a> {
        let from = self.cut.unwrap_or(self.base);

        Left::Text(
            &self.text[index(from - self.base)..index(to - self.base)],
            from,
        )
    }
}

#[cfg(test)]
mod tests;
