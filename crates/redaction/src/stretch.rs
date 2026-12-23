//! One long text redacted a buffer at a time (SEC-05), to what
//! [`Redactor::redact_text`] makes of it held whole.
//!
//! A match no longer than the overlap is cut once all of it, and the
//! overlap after it, is in the buffer. Every longer one is known before
//! the text is read ([`Far`]): its marker is written where it starts, and
//! the text is passed by to where it ends. A cut makes a text of its own
//! of what follows it and what comes before the next, in which a pattern
//! that looks around may match what it did not in the whole; where the
//! buffer cannot tell, it leaves a [`Doubt`] to settle.

use crate::Redactor;
use crate::far::{Doubt, Far, Span};
use crate::stream::{Chunking, Halt, not_utf8};
use crate::walk::{Step, View, Walk};

/// Takes what a redaction writes.
pub(crate) type Emit<'e> = dyn FnMut(&str) -> Result<(), Halt> + 'e;

/// A buffer as one step reads it.
#[derive(Clone, Copy)]
struct Scene<'t> {
    text: &'t str,
    /// Where a search in it stops: its end, or a character before it, so
    /// that no match takes the buffer's end for the text's.
    stop: usize,
    /// A match that starts before it is all in the buffer, or far.
    limit: usize,
    /// Whether the text ends with the buffer.
    end: bool,
}

impl<'t> Scene<'t> {
    fn new(text: &'t str, overlap: usize, end: bool) -> Self {
        let stop = if end {
            text.len()
        } else {
            text.floor_char_boundary(text.len().saturating_sub(1))
        };
        let limit = if end {
            stop
        } else {
            text.floor_char_boundary(stop.saturating_sub(overlap))
        };

        Self {
            text,
            stop,
            limit,
            end,
        }
    }

    /// Whether a match that starts at `at` is one of the text's.
    fn confirms(&self, at: usize) -> bool {
        self.end || at < self.limit
    }
}

/// A match that waits for more of the text to be told: where it starts.
struct Waits(u64);

/// One long text on its way to being redacted.
pub(crate) struct Stretch<'r, 'f> {
    redactor: &'r Redactor,
    far: &'f Far<'r>,
    chunking: Chunking,
    /// What is read and not yet written, after `lead` bytes written
    /// already and kept as what precedes it.
    buffer: Vec<u8>,
    lead: usize,
    /// The text's offset the buffer starts at.
    base: u64,
    /// How long the buffer is to be before it is scanned again.
    want: usize,
    /// Where the stretch being written starts: the text, or the end of
    /// the last match cut.
    begun: u64,
    /// Whether a match was cut right before what is not yet written.
    fresh: bool,
    /// Where the stretch that match was cut from starts, when only a
    /// stretch holds it, so what follows it is still that stretch's.
    within: Option<u64>,
    /// Where each rule's next match is searched from.
    from: Vec<u64>,
    /// The end of the match being passed by, while it is not in sight.
    passing: Option<u64>,
    /// Each rule that may match from a cut to past the buffer, or none for
    /// any that may end where the stretch does, with where the cut is,
    /// until where the next one is known.
    open: Vec<(Option<usize>, u64)>,
    /// The rules that look around where a match starts and can match more
    /// than the overlap, each on its way from a cut.
    starting: Vec<(usize, Walk<'r>)>,
    pub(crate) rules: Vec<String>,
    pub(crate) doubts: Vec<Doubt>,
}

impl<'r, 'f> Stretch<'r, 'f> {
    pub(crate) fn new(redactor: &'r Redactor, far: &'f Far<'r>, chunking: Chunking) -> Self {
        let count = redactor.rules.len();
        let starting = (0..count).filter_map(|i| far.program(i).map(|program| (i, program)));

        Self {
            redactor,
            far,
            chunking,
            buffer: Vec::new(),
            lead: 0,
            base: 0,
            want: chunking.whole(),
            begun: 0,
            fresh: false,
            within: None,
            from: vec![0; count],
            passing: None,
            open: Vec::new(),
            starting: starting
                .filter(|(_, program)| program.looks_first)
                .map(|(i, program)| (i, Walk::new(program, true)))
                .collect(),
            rules: Vec::new(),
            doubts: Vec::new(),
        }
    }

    /// Takes the next `bytes` of the text.
    pub(crate) fn push(&mut self, bytes: &[u8], emit: &mut Emit<'_>) -> Result<(), Halt> {
        self.buffer.extend_from_slice(bytes);
        while self.buffer.len() >= self.want {
            self.step(false, emit)?;
        }

        Ok(())
    }

    /// Redacts what is left, where the text ends.
    pub(crate) fn finish(&mut self, emit: &mut Emit<'_>) -> Result<(), Halt> {
        self.step(true, emit)
    }

    /// Cuts every match in sight, writes what no later match can reach,
    /// and drops what is written.
    fn step(&mut self, end: bool, emit: &mut Emit<'_>) -> Result<(), Halt> {
        let mut buffer = std::mem::take(&mut self.buffer);
        let text = match std::str::from_utf8(&buffer) {
            Ok(text) => text,
            // The next bytes complete its last character.
            Err(e) if !end && e.error_len().is_none() => {
                std::str::from_utf8(&buffer[..e.valid_up_to()]).unwrap_or_default()
            }
            Err(e) => return Err(not_utf8(e)),
        };
        let overlap = self.chunking.overlap;
        let scene = Scene::new(text, overlap, end);
        let (start, waits) = self.cut(scene, emit)?;
        if end {
            self.resolve(self.base + text.len() as u64);
            return self.write(scene, start, text.len(), emit);
        }
        // What may still end a stretch a later match cuts is kept.
        let reach = waits.map_or(scene.limit, |Waits(at)| self.index(at));
        let upto = text
            .floor_char_boundary(reach.saturating_sub(overlap))
            .max(start);
        if self.passing.is_none() {
            emit(&text[start..upto])?;
        }
        self.fresh &= upto == start;
        // With the character before it, which a word boundary reads.
        let keep = text.floor_char_boundary(upto.saturating_sub(1));
        self.lead = upto - keep;
        self.base += keep as u64;
        buffer.drain(..keep);
        self.buffer = buffer;
        self.want = self
            .chunking
            .whole()
            .max(self.buffer.len() + self.chunking.chunk);

        Ok(())
    }

    /// The buffer's index of the text's offset `at`.
    fn index(&self, at: u64) -> usize {
        usize::try_from(at.saturating_sub(self.base)).unwrap_or(usize::MAX)
    }

    /// Writes each stretch a match ends, and the match's marker. Returns
    /// where the stretch after the last starts, and the match that waits.
    fn cut(
        &mut self,
        scene: Scene<'_>,
        emit: &mut Emit<'_>,
    ) -> Result<(usize, Option<Waits>), Halt> {
        let mut start = self.lead;
        let here = self.base + start as u64;
        let mut next = vec![None; self.from.len()];
        for (i, span) in next.iter_mut().enumerate() {
            self.from[i] = here.max(self.from[i]);
            *span = self.next(scene, i, self.from[i]);
        }
        if let Some(to) = self.passing {
            self.resolve_first(scene, &next);
            let mut found = self.with_inner(next.clone());
            let (to, waits) = self.pass(scene, &mut found, to);
            if waits.is_some() || !(scene.end || self.index(to) <= scene.limit) {
                self.passing = Some(to);
                return Ok((start, waits));
            }
            start = self.start_after(scene, &mut next, to);
        }
        loop {
            let alone = self.fresh && (scene.end || self.first_start(scene, &next).is_some());
            self.resolve_first(scene, &next);
            let mut found = next.clone();
            if !alone || self.within.is_some() {
                found = self.with_inner(found);
            }
            // A match that starts right at the cut was the stretch's before
            // the cut was.
            let known =
                self.within.is_some() && found.iter().flatten().any(|(s, _)| *s == self.begun);
            if self.fresh && !alone && !known && !self.uncover(scene, start, &mut found) {
                return Ok((start, Some(Waits(self.begun))));
            }
            let first = found.iter().enumerate();
            let first = first
                .filter_map(|(i, span)| span.map(|(s, e)| (s, i, e)))
                .min()
                .filter(|(s, ..)| scene.confirms(self.index(*s)));
            let Some((at, rule, to)) = first else {
                return Ok((start, None));
            };
            if self.waits(scene, rule, (at, to)) {
                // The stretch before it is kept while it is still whole.
                let from = if alone { self.begun } else { at };
                return Ok((start, Some(Waits(from))));
            }
            let inner = next[rule] != Some((at, to));
            self.write(scene, start, self.index(at), emit)?;
            if !inner {
                self.doubt_overlapped(at);
            }
            self.within = inner.then(|| self.within.unwrap_or(self.begun));
            let name = self.redactor.rules[rule].name();
            emit(&format!("[REDACTED:{name}]"))?;
            self.rules.push(name.to_owned());
            let (to, waits) = self.pass(scene, &mut found, to);
            if waits.is_some() || !(scene.end || self.index(to) <= scene.limit) {
                self.passing = Some(to);
                return Ok((self.index(at), waits));
            }
            start = self.start_after(scene, &mut next, to);
        }
    }

    /// Starts a stretch at `to`, where a cut ends, and searches again
    /// from there for each of the `next` matches before it. Returns its
    /// index.
    fn start_after(&mut self, scene: Scene<'_>, next: &mut [Option<Span>], to: u64) -> usize {
        self.passing = None;
        self.begun = to;
        self.fresh = true;
        for (i, span) in next.iter_mut().enumerate() {
            self.from[i] = to.max(self.from[i]);
            if span.is_some_and(|(s, _)| s < to) {
                *span = self.next(scene, i, to);
            }
        }

        self.index(to)
    }

    /// The first match of the rule `i` from `from`: the far one, or the
    /// one in the buffer before it.
    fn next(&self, scene: Scene<'_>, i: usize, from: u64) -> Option<Span> {
        let far = self.far.next(i, from);
        let near = self.redactor.rules[i]
            .next_span(scene.text, self.index(from), scene.stop)
            .map(|(s, e)| (self.base + s as u64, self.base + e as u64));

        match (far, near) {
            (Some(far), Some(near)) if near.0 < far.0 => Some(near),
            (Some(far), _) => Some(far).filter(|(s, _)| self.index(*s) < scene.stop),
            (None, near) => near,
        }
    }

    /// The `next` match of each rule, or the one before it that only the
    /// stretch holds, as a text of its own.
    fn with_inner(&self, mut next: Vec<Option<Span>>) -> Vec<Option<Span>> {
        for (i, span) in next.iter_mut().enumerate() {
            let inner = self.far.next_inner(i, self.from[i]);
            *span = inner.into_iter().chain(*span).min();
        }

        next
    }

    /// Whether the match `span` of the rule `i` may end elsewhere once
    /// more of the text is read.
    fn waits(&self, scene: Scene<'_>, i: usize, span: Span) -> bool {
        !(scene.end || self.far.knows(i, span) || self.index(span.1) <= scene.limit)
    }

    /// Passes every match of `found` that overlaps the one that ends at
    /// `to`, each rule's next in turn. Returns where the last ends, and
    /// the first that waits, if one does.
    fn pass(
        &mut self,
        scene: Scene<'_>,
        found: &mut [Option<Span>],
        mut to: u64,
    ) -> (u64, Option<Waits>) {
        let mut waits: Option<u64> = None;
        let mut before = None;
        while before != Some(to) {
            before = Some(to);
            for (i, span) in found.iter_mut().enumerate() {
                // The rules after one that waits are passed all the same:
                // what is kept starts at the first that waits.
                let at = self.pass_rule(scene, (i, span), &mut to);
                waits = at.into_iter().chain(waits).min();
            }
        }

        (to, waits.map(Waits))
    }

    /// Passes each match of the rule `i` from `span` on that starts before
    /// `to`, which moves on to where the last ends. Returns where the one
    /// that waits starts, if one does.
    fn pass_rule(
        &mut self,
        scene: Scene<'_>,
        (i, span): (usize, &mut Option<Span>),
        to: &mut u64,
    ) -> Option<u64> {
        while let Some((s, e)) = span.filter(|(s, _)| *s < *to && scene.confirms(self.index(*s))) {
            if self.waits(scene, i, (s, e)) {
                return Some(s);
            }
            *to = e.max(*to);
            self.from[i] = e;
            *span = self.next(scene, i, e);
        }

        None
    }

    /// Puts in `found` the matches a cut uncovers: those that start right
    /// at `start`, where the last match was cut, in a stretch whose end is
    /// not known yet. One whose end is in sight is redacted as a text of
    /// its own, and needs none of this. False when it may still end within
    /// the overlap past one of them, so a match that ends with it could
    /// overlap that one.
    fn uncover(&mut self, scene: Scene<'_>, start: usize, found: &mut [Option<Span>]) -> bool {
        let text = &scene.text[start..];
        let stop = scene.stop.saturating_sub(start);
        let at = self.base + start as u64;
        let (mut near, mut any) = (0, false);
        for (i, rule) in self.redactor.rules.iter().enumerate() {
            if self.far.program(i).is_some() {
                continue;
            }
            if let Some(end) = rule.span_at_start(text, stop) {
                near = near.max(end);
                found[i] = Some((at, at + end as u64));
            }
        }
        let view = View {
            bytes: text.as_bytes(),
            base: 0,
            end: false,
        };
        let mut open = Vec::new();
        for (i, walk) in &mut self.starting {
            if self.far.next_inner(*i, at).is_some_and(|(s, _)| s == at) {
                any = true;
                continue;
            }
            walk.restart(0);
            match walk.run(view) {
                Step::Found(Some((_, end))) if end > 0 => {
                    near = near.max(usize::try_from(end).unwrap_or(usize::MAX));
                    found[*i] = Some((at, at + end));
                }
                Step::Found(_) => {}
                Step::More => open.push((Some(*i), at)),
            }
        }
        if near > 0 && start + near + self.chunking.overlap > scene.limit {
            return false;
        }
        if any || near > 0 {
            // What ends with the stretch may overlap what starts with it.
            open.push((None, at));
        }
        self.open.append(&mut open);

        true
    }

    /// Ends the stretches the open rules may match in where the first of
    /// the `next` matches does, once that is known.
    fn resolve_first(&mut self, scene: Scene<'_>, next: &[Option<Span>]) {
        if let Some(at) = self.first_start(scene, next) {
            self.resolve(at);
        }
    }

    /// Where the first of the `next` matches starts, once that is known.
    fn first_start(&self, scene: Scene<'_>, next: &[Option<Span>]) -> Option<u64> {
        let starts = next.iter().flatten().map(|(s, _)| *s);

        starts.min().filter(|s| scene.confirms(self.index(*s)))
    }

    /// Leaves in doubt whether a match that ends with a stretch, at `to`,
    /// starts in the one only the stretch holds that was cut last. One that
    /// can be longer than the overlap is in doubt already.
    fn doubt_overlapped(&mut self, to: u64) {
        let near = to - self.begun < self.chunking.overlap as u64;
        if let Some(from) = self.within.filter(|_| near) {
            self.doubts.push(Doubt {
                from,
                to,
                cuts: Vec::new(),
                rule: None,
                short: Some(self.begun),
            });
        }
    }

    /// Ends the stretches the open rules may match in at `to`.
    fn resolve(&mut self, to: u64) {
        self.doubts
            .extend(self.open.drain(..).map(|(rule, from)| Doubt {
                from,
                to,
                cuts: Vec::new(),
                rule,
                short: None,
            }));
    }

    /// Writes the stretch of the buffer from `start` that ends at `end`,
    /// redacted as a text that ends there.
    fn write(
        &mut self,
        scene: Scene<'_>,
        start: usize,
        end: usize,
        emit: &mut Emit<'_>,
    ) -> Result<(), Halt> {
        // One a match cut starts as a text of its own; one partly
        // written already reads what precedes it.
        let (text, from) = if self.fresh {
            (&scene.text[start..end], 0)
        } else {
            (&scene.text[..end], start)
        };
        let settled = self.redactor.redact_from(text, from);
        if settled.redacted.limited {
            return Err(Halt::Limited);
        }
        self.rules.extend(settled.redacted.rules);
        // The text's own end, at which nothing matches that did not in the
        // whole, is no cut.
        let at = self.base + start as u64;
        let to = self.base + end as u64;
        let cuts: Vec<u64> = settled.cuts.iter().map(|c| at + *c as u64).collect();
        let first = cuts.last().copied();
        let cut = !scene.end || end < scene.text.len();
        if at > self.begun && (cut || first.is_some()) {
            // Its start was written before its end was known.
            self.doubts.push(Doubt {
                from: self.begun,
                to,
                cuts,
                rule: None,
                // What ends where the match in sight starts may start
                // before what is in sight.
                short: first
                    .filter(|c| c - at < self.chunking.overlap as u64)
                    .and(Some(to)),
            });
        }

        emit(&settled.redacted.text)
    }
}

#[cfg(test)]
mod tests;
