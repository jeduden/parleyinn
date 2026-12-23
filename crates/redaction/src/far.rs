//! The matches of a long text no buffer is sure to hold (SEC-05): each
//! rule that can match more than the overlap is walked over the text
//! before any of it is redacted, and again over what a cut may let match.

use std::collections::BTreeSet;
use std::io::{Read, Seek};

use crate::SCAN_LIMIT_FACTOR;
use crate::rule::RedactionRule;
use crate::stream::Halt;
use crate::walk::{Program, Step, Walk};
use crate::windows::{Window, Windows};

/// Where a match starts and ends in the text.
pub(crate) type Span = (u64, u64);

/// All of the text, wherever it ends.
const TEXT: Span = (0, u64::MAX);

/// A part of the text a cut made a text of its own, in which some rules
/// may match what no buffer held.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Doubt {
    pub(crate) from: u64,
    pub(crate) to: u64,
    /// Where matches the buffer held cut it again, each cut before the one
    /// that let it match: each asked only when nothing is found up to
    /// `to` and the ones before it.
    pub(crate) cuts: Vec<u64>,
    /// The one rule that may match from its start; none when any rule
    /// that looks around later may, as its end is one.
    pub(crate) rule: Option<usize>,
    /// A match no longer than the overlap may be hidden too: one that ends
    /// where the part does and starts before here.
    pub(crate) short: Option<u64>,
}

/// Every match found before the text is redacted, by rule.
#[derive(Debug)]
pub(crate) struct Far<'r> {
    /// Each rule's program.
    programs: Vec<&'r Program>,
    overlap: u64,
    spans: Vec<BTreeSet<Span>>,
    /// Those found in a part a cut made, matches of that part alone.
    inner: Vec<BTreeSet<Span>>,
    /// How many matches were kept, one found again among them.
    kept: usize,
    /// The doubts settled.
    settled: BTreeSet<Doubt>,
    /// How much of the text was read, over all its readings, for every
    /// rule and for each alone.
    taken: u64,
    alone: Vec<u64>,
    /// How far the text was read.
    read: u64,
}

impl<'r> Far<'r> {
    /// None found yet, for `rules` and an `overlap` in bytes.
    ///
    /// # Errors
    ///
    /// Halts at the scan limit when a rule has no program, so nothing is
    /// written that it was not walked over.
    pub(crate) fn new(rules: &'r [RedactionRule], overlap: usize) -> Result<Self, Halt> {
        let programs = rules
            .iter()
            .map(|rule| rule.program().ok_or(Halt::Limited))
            .collect::<Result<_, _>>()?;

        Ok(Self {
            programs,
            overlap: overlap as u64,
            spans: vec![BTreeSet::new(); rules.len()],
            inner: vec![BTreeSet::new(); rules.len()],
            kept: 0,
            settled: BTreeSet::new(),
            taken: 0,
            alone: vec![0; rules.len()],
            read: 0,
        })
    }

    /// The program of the rule `i`, when it can match more than the
    /// overlap.
    pub(crate) fn program(&self, i: usize) -> Option<&'r Program> {
        Some(self.programs[i]).filter(|program| self.exceeds(program))
    }

    fn exceeds(&self, program: &Program) -> bool {
        program.exceeds(usize::try_from(self.overlap).unwrap_or(usize::MAX))
    }

    /// The first match found of the rule `i` that starts at `from` or
    /// past it.
    pub(crate) fn next(&self, i: usize, from: u64) -> Option<Span> {
        self.spans[i].range((from, 0)..).next().copied()
    }

    /// The first match of the rule `i` a doubt hid that starts at `from`
    /// or past it.
    pub(crate) fn next_inner(&self, i: usize, from: u64) -> Option<Span> {
        self.inner[i].range((from, 0)..).next().copied()
    }

    /// Whether `span` of the rule `i` is one found here, its end known.
    pub(crate) fn knows(&self, i: usize, span: Span) -> bool {
        self.spans[i].contains(&span) || self.inner[i].contains(&span)
    }

    /// Finds every match longer than the overlap in all of `text`.
    pub(crate) fn find<R: Read + Seek>(&mut self, text: &mut Windows<'_, R>) -> Result<(), Halt> {
        let walks = self.walks(|(_, program)| self.exceeds(program), false);

        self.search(text, walks, TEXT, None)
    }

    /// Finds what the doubts not settled yet hide; whether there is any.
    pub(crate) fn settle<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        doubts: Vec<Doubt>,
    ) -> Result<bool, Halt> {
        let before = self.count();
        for doubt in doubts {
            if self.settled.contains(&doubt) {
                continue;
            }
            let kept = self.kept;
            for &to in [doubt.to].iter().chain(&doubt.cuts) {
                self.ask(text, &doubt, to)?;
                if self.kept > kept {
                    break;
                }
            }
            self.settled.insert(doubt);
        }

        Ok(self.count() > before)
    }

    /// Walks the rules of `doubt` over its part, up to `to`, as a text of
    /// its own.
    fn ask<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        doubt: &Doubt,
        to: u64,
    ) -> Result<(), Halt> {
        let walks = match doubt.rule {
            Some(rule) => self.walks(|(i, _)| i == rule, true),
            None => {
                let hides = |program: &Program| doubt.short.is_some() || self.exceeds(program);
                self.walks(|(_, program)| program.looks_later && hides(program), false)
            }
        };

        self.search(text, walks, (doubt.from, to), doubt.short)
    }

    fn count(&self) -> usize {
        self.inner.iter().map(BTreeSet::len).sum()
    }

    fn walks(
        &self,
        wanted: impl Fn((usize, &Program)) -> bool,
        anchored: bool,
    ) -> Vec<(usize, Walk<'r>)> {
        let programs = self.programs.iter().enumerate();

        programs
            .filter(|(i, program)| wanted((*i, program)))
            .map(|(i, program)| (i, Walk::new(program, anchored)))
            .collect()
    }

    /// Takes `walks` through `within` of `text`, a text of its own,
    /// keeping what they find, a match no longer than the overlap only
    /// where it ends, and when it starts before `short`.
    fn search<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        mut walks: Vec<(usize, Walk<'r>)>,
        within: Span,
        short: Option<u64>,
    ) -> Result<(), Halt> {
        let mut k = text.holding(within.0, within.0);
        while !walks.is_empty() {
            let window = text.window(k)?;
            self.read = self.read.max(window.past());
            self.takes(window.bytes.len() - window.carried)?;
            let mut on = Vec::with_capacity(walks.len());
            for (i, mut walk) in walks {
                if self.follow(text, &window, (i, &mut walk), (within, short))? {
                    on.push((i, walk));
                }
            }
            walks = on;
            k += 1;
        }

        Ok(())
    }

    /// Takes the walk of the rule `i` to the end of `window`, going back
    /// to earlier ones where a search starts before it. Whether the text
    /// goes on for it.
    fn follow<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        window: &Window,
        (i, walk): (usize, &mut Walk<'r>),
        (within, short): (Span, Option<u64>),
    ) -> Result<bool, Halt> {
        loop {
            let at = within.0 + walk.at();
            let k = text.holding(at, within.0);
            let earlier = if window.base > text.base(k) {
                self.alone[i] += window.bytes.len() as u64;
                Some(text.window(k)?)
            } else {
                None
            };
            let step = walk.run(earlier.as_ref().unwrap_or(window).view(within));
            match step {
                Step::More if earlier.is_none() => return Ok(true),
                Step::More => {}
                Step::Found(None) => return Ok(false),
                Step::Found(Some(span)) => {
                    if !self.keep(i, walk, span, (within, short))? {
                        return Ok(false);
                    }
                }
            }
        }
    }

    /// Keeps the match `span` of the rule `i`, and has `walk` search on
    /// past it. Whether it does.
    fn keep(
        &mut self,
        i: usize,
        walk: &mut Walk<'r>,
        (start, end): Span,
        (within, short): (Span, Option<u64>),
    ) -> Result<bool, Halt> {
        // A walk of one start keeps what it finds whatever its length:
        // it was asked for because no buffer could tell.
        let alone = walk.anchored();
        let ends = within.0 + end == within.1;
        let asked = alone || (ends && short.is_some_and(|before| within.0 + start < before));
        if end - start > self.overlap || (asked && end > start) {
            let of = if within == TEXT {
                &mut self.spans
            } else {
                &mut self.inner
            };
            self.kept += 1;
            of[i].insert((within.0 + start, within.0 + end));
        }
        // Past an empty match, a byte on is a character on: no match
        // starts inside one.
        let on = if end > start { end } else { end + 1 };
        self.alone[i] += walk.at().saturating_sub(on);
        walk.restart(on);
        self.within_limit(self.alone[i])?;

        Ok(!alone)
    }

    /// Counts `bytes` of the text as read for every rule.
    pub(crate) fn takes(&mut self, bytes: usize) -> Result<(), Halt> {
        self.taken += bytes as u64;

        self.within_limit(0)
    }

    /// Counts the text as read once more, whole.
    pub(crate) fn takes_all(&mut self) -> Result<(), Halt> {
        self.taken += self.read;

        self.within_limit(0)
    }

    /// Halts once the readings for every rule and `alone` for one come to
    /// more than the redaction scan limit.
    fn within_limit(&self, alone: u64) -> Result<(), Halt> {
        let most = self.read.saturating_mul(SCAN_LIMIT_FACTOR as u64);
        if self.taken + alone > most {
            return Err(Halt::Limited);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
