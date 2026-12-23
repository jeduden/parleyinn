//! One pattern searched in a text never held whole (SEC-05): the
//! automaton the pattern compiles to is stepped a byte at a time, each
//! thread carrying where its match started, so a match is found however
//! far apart it starts and ends, in memory the pattern bounds. It finds
//! what [`regex_automata::meta::Regex`] finds: the leftmost match, and
//! of those that start there the one the pattern prefers.

use regex_automata::nfa::thompson::{NFA, State, WhichCaptures};
use regex_automata::util::look::Look;
use regex_automata::util::primitives::StateID;
use regex_automata::util::syntax;

/// The bytes a look-around may read on each side: one character.
pub(crate) const CONTEXT: usize = 4;

/// A pattern compiled to be walked.
#[derive(Debug, Clone)]
pub(crate) struct Program {
    nfa: NFA,
    longest: Option<usize>,
    /// The bytes a match that is not empty can start with.
    first: Box<[bool; 256]>,
    /// Whether it looks around where a match starts.
    pub(crate) looks_first: bool,
    /// Whether it looks around past a match's first byte.
    pub(crate) looks_later: bool,
}

impl Program {
    /// `pattern` compiled within `size_limit` bytes; none when it does
    /// not compile.
    pub(crate) fn new(pattern: &str, size_limit: usize) -> Option<Self> {
        let hir = syntax::parse(pattern).ok()?;
        let config = NFA::config()
            .which_captures(WhichCaptures::None)
            .nfa_size_limit(Some(size_limit));
        let nfa = NFA::compiler()
            .configure(config)
            .build_from_hir(&hir)
            .ok()?;
        let mut first = Box::new([false; 256]);
        let start = reached(&nfa, vec![nfa.start_anchored()], |_| None);
        let mut next = Vec::new();
        for id in &start {
            for (byte, starts) in (0..=u8::MAX).zip(first.iter_mut()) {
                let to = moved(nfa.state(*id), byte);
                *starts |= to.is_some();
                next.extend(to);
            }
        }
        let later = reached(&nfa, next, Some);

        Some(Self {
            longest: hir.properties().maximum_len(),
            looks_first: looks(&nfa, &start),
            looks_later: looks(&nfa, &later),
            nfa,
            first,
        })
    }

    /// Whether a match can be longer than `length` bytes.
    pub(crate) fn exceeds(&self, length: usize) -> bool {
        self.longest.is_none_or(|longest| longest > length)
    }
}

/// Whether one of `states` looks around.
fn looks(nfa: &NFA, states: &[StateID]) -> bool {
    states
        .iter()
        .any(|id| matches!(nfa.state(*id), State::Look { .. }))
}

/// Every state reached from `states` without a byte, and past each byte
/// `through` lets by.
fn reached(
    nfa: &NFA,
    mut states: Vec<StateID>,
    through: fn(StateID) -> Option<StateID>,
) -> Vec<StateID> {
    let mut seen = vec![false; nfa.states().len()];
    let mut out = Vec::new();
    while let Some(id) = states.pop() {
        if std::mem::replace(&mut seen[id.as_usize()], true) {
            continue;
        }
        out.push(id);
        let state = nfa.state(id);
        epsilons(state, true, &mut states);
        states.extend((0..=u8::MAX).filter_map(|b| moved(state, b).and_then(through)));
    }

    out
}

/// Pushes the states `state` goes on to without a byte, the preferred
/// one last; a look-around's only when it `holds`.
fn epsilons(state: &State, holds: bool, onto: &mut Vec<StateID>) {
    match state {
        State::Look { next, .. } if holds => onto.push(*next),
        State::Capture { next, .. } => onto.push(*next),
        State::Union { alternates } => onto.extend(alternates.iter().rev()),
        State::BinaryUnion { alt1, alt2 } => onto.extend([*alt2, *alt1]),
        _ => {}
    }
}

/// The state `state` goes to on `byte`.
fn moved(state: &State, byte: u8) -> Option<StateID> {
    match state {
        State::ByteRange { trans } => trans.matches_byte(byte).then_some(trans.next),
        State::Sparse(to) => to.matches_byte(byte),
        State::Dense(to) => to.matches_byte(byte),
        _ => None,
    }
}

/// The part of a text a walk reads: it holds [`CONTEXT`] bytes on each
/// side of where the walk goes, or the text's own start or end.
#[derive(Debug, Clone, Copy)]
pub(crate) struct View<'t> {
    pub(crate) bytes: &'t [u8],
    /// Its offset in the text.
    pub(crate) base: u64,
    /// Whether the text ends where it does.
    pub(crate) end: bool,
}

impl View<'_> {
    /// Its index of the text's offset `at`.
    fn index(&self, at: u64) -> usize {
        usize::try_from(at - self.base)
            .unwrap_or(usize::MAX)
            .min(self.bytes.len())
    }

    /// Where a walk of it stops: the text's end, or with the context
    /// that follows still in it.
    pub(crate) fn until(&self) -> u64 {
        let context = if self.end { 0 } else { CONTEXT };

        self.base + self.bytes.len().saturating_sub(context) as u64
    }
}

/// What a walk found in a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The next match, maybe an empty one, or none in all the text.
    Found(Option<(u64, u64)>),
    /// It goes on in the view that follows.
    More,
}

/// The threads at one place, the preferred first, each with where its
/// match started.
#[derive(Debug, Clone)]
struct Threads {
    order: Vec<(StateID, u64)>,
    /// The round each state last joined in.
    joined: Vec<u64>,
    round: u64,
}

impl Threads {
    fn new(states: usize) -> Self {
        Self {
            order: Vec::new(),
            joined: vec![0; states],
            round: 1,
        }
    }

    fn clear(&mut self) {
        self.order.clear();
        self.round += 1;
    }

    /// Whether `id` was not here yet; it is from now on.
    fn joins(&mut self, id: StateID) -> bool {
        std::mem::replace(&mut self.joined[id.as_usize()], self.round) != self.round
    }
}

/// One pattern on its way through a text.
#[derive(Debug, Clone)]
pub(crate) struct Walk<'p> {
    pub(crate) program: &'p Program,
    /// Whether a match starts only where the text does.
    anchored: bool,
    /// The threads that wait for the look-arounds at `at`, those past
    /// them, and those past the byte at `at`.
    here: Threads,
    closed: Threads,
    past: Threads,
    stack: Vec<StateID>,
    best: Option<(u64, u64)>,
    at: u64,
}

impl<'p> Walk<'p> {
    pub(crate) fn new(program: &'p Program, anchored: bool) -> Self {
        let threads = Threads::new(program.nfa.states().len());

        Self {
            program,
            anchored,
            here: threads.clone(),
            closed: threads.clone(),
            past: threads,
            stack: Vec::new(),
            best: None,
            at: 0,
        }
    }

    /// Whether it matches only where the text starts.
    pub(crate) fn anchored(&self) -> bool {
        self.anchored
    }

    /// The offset it goes on from.
    pub(crate) fn at(&self) -> u64 {
        self.at
    }

    /// Searches anew from `at`.
    pub(crate) fn restart(&mut self, at: u64) {
        self.here.clear();
        self.best = None;
        self.at = at;
    }

    /// Goes on through `view`, which holds what its place asks for.
    pub(crate) fn run(&mut self, view: View<'_>) -> Step {
        let until = view.until();
        loop {
            if self.here.order.is_empty() {
                if self.best.is_some() || (self.anchored && self.at > 0) {
                    return Step::Found(self.best.take());
                }
                self.skip(view, until);
            }
            if self.at >= until && !view.end {
                return Step::More;
            }
            if self.at > until {
                return Step::Found(None);
            }
            if !self.step(view, until) {
                return Step::Found(self.best.take());
            }
        }
    }

    /// With no thread alive, goes on to a byte a match can start with.
    fn skip(&mut self, view: View<'_>, until: u64) {
        if self.anchored || self.at >= until {
            return;
        }
        let first = &self.program.first;
        let ahead = &view.bytes[view.index(self.at)..view.index(until)];
        let passed = ahead.iter().position(|&b| first[usize::from(b)]);
        self.at = passed.map_or(until, |n| self.at + n as u64);
    }

    /// Takes the byte at its place; false when the text ends there.
    fn step(&mut self, view: View<'_>, until: u64) -> bool {
        self.closed.clear();
        for i in 0..self.here.order.len() {
            let (id, start) = self.here.order[i];
            self.close(view, id, start);
        }
        if self.best.is_none() && !(self.anchored && self.at > 0) {
            self.close(view, self.program.nfa.start_anchored(), self.at);
        }
        self.past.clear();
        let byte = (self.at < until).then(|| view.bytes[view.index(self.at)]);
        for &(id, start) in &self.closed.order {
            let state = self.program.nfa.state(id);
            if let State::Match { .. } = state {
                // What this thread is preferred to goes no further.
                self.best = Some((start, self.at));
                break;
            }
            let to = byte.and_then(|b| moved(state, b));
            if let Some(to) = to.filter(|to| self.past.joins(*to)) {
                self.past.order.push((to, start));
            }
        }
        std::mem::swap(&mut self.here, &mut self.past);
        self.at += u64::from(byte.is_some());

        byte.is_some()
    }

    /// Adds what `id` reaches at its place without a byte.
    fn close(&mut self, view: View<'_>, id: StateID, start: u64) {
        self.stack.push(id);
        while let Some(id) = self.stack.pop() {
            if !self.closed.joins(id) {
                continue;
            }
            let state = self.program.nfa.state(id);
            let holds = match state {
                State::Look { look, .. } => self.holds(*look, view),
                _ => true,
            };
            if state.is_epsilon() {
                epsilons(state, holds, &mut self.stack);
            } else {
                self.closed.order.push((id, start));
            }
        }
    }

    /// Whether `look` holds at its place.
    fn holds(&self, look: Look, view: View<'_>) -> bool {
        match look {
            Look::Start => self.at == 0,
            Look::End => view.end && self.at == view.until(),
            _ => {
                let matcher = self.program.nfa.look_matcher();
                matcher.matches(look, view.bytes, view.index(self.at))
            }
        }
    }
}

#[cfg(test)]
mod tests;
