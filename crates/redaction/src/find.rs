//! Every match in a text too long to hold (SEC-05), found before any of it
//! is written: what [`Matches`] finds in it held whole.
//!
//! All of the text, then each stretch between two of the matches found, is
//! scanned as a text of its own, in two goes. First each rule that can
//! match more than the overlap is walked over it ([`Walk`]), so that its
//! matches are found however far apart they start and end. Then a buffer
//! moves over it that holds each match of the other rules whole, and what
//! both found is merged in order. A stretch the buffer holds when the match
//! after it is known is scanned by [`Matches`] itself.
//!
//! Every scan takes what it reads off one allowance, so the redaction scan
//! limit is reached where it is for a text held whole. Here alone it is
//! reached too by a rule whose searches read the same text again and again,
//! by one that cannot be walked, and by more matches than are held at a
//! time.

use std::io::{Read, Seek};
use std::iter::Peekable;
use std::vec::IntoIter;

use crate::held::Matches;
use crate::rule::RedactionRule;
use crate::stream::{Chunking, Halt, characters};
use crate::walk::{Program, Step, Walk};
use crate::windows::{Window, Windows};
use crate::{Match, Redactor, SCAN_LIMIT_FACTOR, index};

/// Where a part of the text starts and ends.
type ByteSpan = (u64, u64);

/// The most matches held at a time: 6 MiB of them, at 24 bytes each. So what
/// is held stays under the 32 MiB SEC-05 allows, in both of its phases:
///
/// - while they are found, 23 MiB: the matches, twice while the walks' are
///   merged with the buffer's, beside a buffer of at most 11 MiB;
/// - once all are found and the buffer is gone, 20 MiB: the matches, and
///   14 MiB for the name of each one's rule.
pub(crate) const MOST_MATCHES: usize = 1 << 18;

/// Every match of the rules of `redactor` in `text`, in order and none
/// overlapping another, with a buffer of `chunking`.
///
/// # Errors
///
/// Halts where [`Finder::new`], [`Finder::scan`] or a reading of `text`
/// does.
pub(crate) fn every_match<R: Read + Seek>(
    redactor: &Redactor,
    text: &mut Windows<'_, R>,
    chunking: Chunking,
) -> Result<Vec<Match>, Halt> {
    let length = text.length()?;
    let mut finder = Finder::new(redactor, chunking, length)?;
    finder.scan(text, (0, length), true)?;
    while let Some(part) = finder.parts.pop() {
        finder.scan(text, part, false)?;
    }
    finder.found.sort_unstable();

    Ok(finder.found)
}

/// Takes `bytes` off what may still be read; halts when that is less.
fn takes(allowance: &mut u64, bytes: u64) -> Result<(), Halt> {
    *allowance = allowance.checked_sub(bytes).ok_or(Halt::Limited)?;

    Ok(())
}

/// The search for every match in one text.
struct Finder<'r> {
    redactor: &'r Redactor,
    /// Each rule's program.
    programs: Vec<&'r Program>,
    chunking: Chunking,
    /// How much of the text the scans may still read together.
    allowance: u64,
    /// How much of it the walks of each rule may still read again.
    again: Vec<u64>,
    /// The matches found so far, in no order.
    found: Vec<Match>,
    /// The most matches held at a time.
    most: usize,
    /// The stretches between two matches that are to be scanned yet.
    parts: Vec<ByteSpan>,
}

impl<'r> Finder<'r> {
    /// For a text of `length` bytes.
    ///
    /// # Errors
    ///
    /// Halts at the scan limit when a rule has no program, so nothing is
    /// written that it was not walked over.
    fn new(redactor: &'r Redactor, chunking: Chunking, length: u64) -> Result<Self, Halt> {
        let programs = redactor.rules.iter().map(RedactionRule::program);
        let programs: Vec<_> = programs.collect::<Option<_>>().ok_or(Halt::Limited)?;
        let allowance = length.saturating_mul(SCAN_LIMIT_FACTOR);

        Ok(Self {
            redactor,
            again: vec![allowance; programs.len()],
            programs,
            chunking,
            allowance,
            found: Vec::new(),
            most: MOST_MATCHES,
            parts: Vec::new(),
        })
    }

    /// Scans `part` of `text`, a text of its own, the `whole` of it or a
    /// stretch between two matches.
    ///
    /// # Errors
    ///
    /// Halts when `text` cannot be read, or at the scan limit.
    fn scan<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        part: ByteSpan,
        whole: bool,
    ) -> Result<(), Halt> {
        takes(&mut self.allowance, part.1 - part.0)?;
        let far = self.walk(text, part, whole)?;
        let mut buffer = Buffer {
            part,
            searched: self.near(whole).map(|rule| (rule, part.0)).collect(),
            far: far.into_iter().peekable(),
            bytes: Vec::new(),
            base: part.0,
            last: None,
        };
        let mut want = self.chunking.whole();
        for k in text.holding(part.0, part.0).. {
            let window = text.window(k)?;
            buffer.take(&window);
            let end = window.end || buffer.past() == part.1;
            if end || buffer.bytes.len() >= want {
                self.step(&mut buffer, end)?;
                want = self
                    .chunking
                    .whole()
                    .max(buffer.bytes.len() + self.chunking.chunk);
            }
            if end {
                break;
            }
        }

        Ok(())
    }

    /// Each rule that may match in a part of the text, with its program:
    /// every one in the `whole`, and in a stretch between two matches those
    /// that look around.
    ///
    /// No rule matched a byte of such a stretch in the text it was cut
    /// from, which every rule was searched for in. A rule that looks around
    /// nowhere would have: what it matches in the stretch it matches there
    /// from the same place, or something longer.
    fn asked(&self, whole: bool) -> impl Iterator<Item = (usize, &'r Program)> {
        let programs = self.programs.iter().copied().enumerate();

        programs.filter(move |(_, p)| whole || p.looks_first || p.looks_later)
    }

    /// The rules of a part whose every match the buffer holds whole.
    fn near(&self, whole: bool) -> impl Iterator<Item = usize> {
        let overlap = self.chunking.overlap;

        self.asked(whole)
            .filter(move |(_, p)| !p.exceeds(overlap))
            .map(|(rule, _)| rule)
    }

    /// The walks of the other rules over a part.
    ///
    /// Where a match starts past the first character of a stretch between two
    /// matches, a look-around reads what it did in the text the stretch was
    /// cut from. So a rule that looks around nowhere else can match only from
    /// that first character, for the reason [`Self::asked`] gives.
    fn far(&self, whole: bool) -> Vec<(usize, Walk<'r>)> {
        self.asked(whole)
            .filter(|(_, p)| p.exceeds(self.chunking.overlap))
            .map(|(rule, p)| (rule, Walk::new(p, !(whole || p.looks_later))))
            .collect()
    }

    /// The matches in `part` of the rules that can match more than the
    /// overlap, in order.
    fn walk<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        part: ByteSpan,
        whole: bool,
    ) -> Result<Vec<Match>, Halt> {
        let mut matches = Vec::new();
        let mut walks = self.far(whole);
        let mut k = text.holding(part.0, part.0);
        while !walks.is_empty() {
            let window = text.window(k)?;
            let mut on = Vec::with_capacity(walks.len());
            for (rule, mut walk) in walks {
                if self.follow(text, &window, (rule, &mut walk), part, &mut matches)? {
                    on.push((rule, walk));
                }
            }
            walks = on;
            k += 1;
        }
        matches.sort_unstable();

        Ok(matches)
    }

    /// Takes the walk of `rule` over `part` to the end of `window`, going
    /// back to earlier ones where a search starts before it, and adds what
    /// it finds to `matches`. Whether the part goes on for it.
    fn follow<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        window: &Window,
        (rule, walk): (usize, &mut Walk<'r>),
        part: ByteSpan,
        matches: &mut Vec<Match>,
    ) -> Result<bool, Halt> {
        loop {
            let k = text.holding(part.0 + walk.at(), part.0);
            let earlier = if window.base > text.base(k) {
                takes(&mut self.again[rule], window.bytes.len() as u64)?;
                Some(text.window(k)?)
            } else {
                None
            };
            match walk.run(earlier.as_ref().unwrap_or(window).view(part)) {
                Step::More if earlier.is_none() => return Ok(true),
                Step::More => {}
                Step::Found(None) => return Ok(false),
                Step::Found(Some((start, end))) => {
                    // Past an empty match, a byte on is a character on: no
                    // match starts inside one.
                    let on = if end > start { end } else { end + 1 };
                    takes(&mut self.again[rule], walk.at().saturating_sub(on))?;
                    walk.restart(on);
                    if end > start {
                        matches.push(Match {
                            start: part.0 + start,
                            rule,
                            end: part.0 + end,
                        });
                        self.holds(matches.len())?;
                    }
                }
            }
        }
    }

    /// Halts when what was found and `more` matches are too many to hold,
    /// each rule's counted, though another's overlaps it.
    fn holds(&self, more: usize) -> Result<(), Halt> {
        if self.found.len() + more > self.most {
            return Err(Halt::Limited);
        }

        Ok(())
    }

    /// Merges the matches that start before the limit of `buffer` into those
    /// before them, and drops what no later step reads. The part ends with
    /// the buffer when it is the `end`.
    fn step(&mut self, buffer: &mut Buffer, end: bool) -> Result<(), Halt> {
        let mut bytes = std::mem::take(&mut buffer.bytes);
        let scene = Scene::new(
            characters(&bytes, end)?,
            buffer.base,
            self.chunking.overlap,
            end,
        );
        let mut near = self.search(buffer, scene)?.into_iter().peekable();
        while let Some(next) = buffer.next(&mut near, scene.base + scene.limit as u64) {
            if !buffer.last.as_mut().is_some_and(|last| last.merges(next)) {
                self.leave(scene, (buffer.cut(), next.start))?;
                self.found.extend(buffer.last.replace(next));
                self.holds(near.len() + buffer.far.len())?;
            }
        }
        if end {
            if let Some(last) = buffer.last.take() {
                self.found.push(last);
                self.leave(scene, (last.end, buffer.part.1))?;
            }
            return self.holds(0);
        }
        let read = scene.read(buffer.cut(), self.chunking.whole());
        bytes.drain(..read);
        buffer.base += read as u64;
        buffer.bytes = bytes;

        Ok(())
    }

    /// The matches of the rules searched for in `buffer` that start before the
    /// limit of `scene` and no earlier step found, in order.
    fn search(&self, buffer: &mut Buffer, scene: Scene<'_>) -> Result<Vec<Match>, Halt> {
        let limit = scene.base + scene.limit as u64;
        let mut matches = Vec::new();
        for (rule, from) in &mut buffer.searched {
            let at = index(*from - scene.base);
            let spans = self.redactor.rules[*rule].spans(scene.text, at, scene.stop);
            *from = limit;
            for (start, end) in spans.take_while(|(start, _)| *start < scene.limit) {
                let end = scene.base + end as u64;
                *from = end.max(limit);
                matches.push(Match {
                    start: scene.base + start as u64,
                    rule: *rule,
                    end,
                });
                self.holds(matches.len() + buffer.far.len())?;
            }
        }
        matches.sort_unstable();

        Ok(matches)
    }

    /// Leaves the stretch `between` two matches to be scanned as a text of
    /// its own: at once when the buffer holds it, else as a part to come.
    fn leave(&mut self, scene: Scene<'_>, between: ByteSpan) -> Result<(), Halt> {
        let (from, to) = between;
        if from < scene.base {
            self.parts.push(between);
            return Ok(());
        }
        let text = &scene.text[index(from - scene.base)..index(to - scene.base)];

        for found in Matches::new(&self.redactor.rules, text, from, &mut self.allowance) {
            if self.found.len() == self.most {
                return Err(Halt::Limited);
            }
            self.found.push(found?);
        }

        Ok(())
    }
}

/// What is held of a part of the text while it is searched.
struct Buffer {
    part: ByteSpan,
    /// Each rule searched for in it, with where its next match is searched
    /// from.
    searched: Vec<(usize, u64)>,
    /// The matches the walks found in the part that are not merged yet.
    far: Peekable<IntoIter<Match>>,
    bytes: Vec<u8>,
    /// The text's offset it starts at.
    base: u64,
    /// The last of the merged matches, which one that starts in it may
    /// still make longer.
    last: Option<Match>,
}

impl Buffer {
    /// The text's offset past it.
    fn past(&self) -> u64 {
        self.base + self.bytes.len() as u64
    }

    /// Takes what `window` holds of the part past it.
    fn take(&mut self, window: &Window) {
        let more = window.part((self.past(), self.part.1));
        self.bytes.extend_from_slice(more);
    }

    /// Where the stretch after the last match starts.
    fn cut(&self) -> u64 {
        self.last.map_or(self.part.0, |last| last.end)
    }

    /// The next match in order: the first of `near`, which it held whole, or
    /// one the walks found that starts before `limit`.
    fn next(&mut self, near: &mut Peekable<IntoIter<Match>>, limit: u64) -> Option<Match> {
        let far = |far: &Match| far.start < limit && near.peek().is_none_or(|near| far < near);

        self.far.next_if(far).or_else(|| near.next())
    }
}

/// A buffer as one step reads it.
#[derive(Clone, Copy)]
struct Scene<'t> {
    text: &'t str,
    /// The text's offset it starts at.
    base: u64,
    /// Where a search in it stops: its end, or a character before it, so
    /// that no match takes the buffer's end for the text's.
    stop: usize,
    /// Every match of a rule searched for in it that starts before here
    /// ends by there.
    limit: usize,
}

impl<'t> Scene<'t> {
    fn new(text: &'t str, base: u64, overlap: usize, end: bool) -> Self {
        let (mut stop, mut limit) = (text.len(), text.len());
        if !end {
            stop = text.floor_char_boundary(stop.saturating_sub(1));
            limit = text.floor_char_boundary(stop.saturating_sub(overlap));
        }

        Self {
            text,
            base,
            stop,
            limit,
        }
    }

    /// How much of it no later step reads: what stands before its limit, or
    /// before the stretch that starts at `cut` while that is no longer than
    /// `most`, but for the character a look-around there reads.
    fn read(&self, cut: u64, most: usize) -> usize {
        let cut = cut.checked_sub(self.base).map(index);
        let from = cut.filter(|cut| self.limit.saturating_sub(*cut) <= most);
        let from = from.unwrap_or(self.limit).min(self.limit);

        self.text.floor_char_boundary(from.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests;
