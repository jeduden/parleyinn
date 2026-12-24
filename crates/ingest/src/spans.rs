//! A run's spans (LMK-01), derived from the record alone (I10): in each
//! writer, a new span starts at each turn, each compaction, each
//! subagent start and end, each new transcript generation, after a run
//! end and where the run's lines come back from another writer. What its
//! first line itself starts names it, and only where that is nothing, the
//! span boundary it falls on: so a turn has one name whether or not a run
//! end was recorded before it. Which lines end a subagent the logs
//! themselves tell, so a run no MCP server served is split as one it did
//! serve. A span is open while its run has no later span and no run end
//! names its last event. Nothing here reads a file, a clock or
//! randomness.

use std::collections::{BTreeMap, BTreeSet};

use record::id::{Address, Seq, WriterId};

use crate::event_marks::{LinePlace, Marks, Turn};
use crate::run::RunKey;
use crate::run_end::{Index, RunEnd};

/// What one writer's log says, in seq order.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    pub writer: WriterId,
    pub events: Vec<(Seq, Marks)>,
}

/// Why a span starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// The first of its run's events in its writer, or the first line
    /// after some that another writer of its run holds, where its first
    /// line starts nothing itself.
    Writer,
    UserTurn,
    ToolTurn,
    /// A turn whose first line does not show who supplied its input:
    /// typed input the record does not classify `user`, or a subagent's
    /// delegated task.
    Turn,
    Compaction,
    SubagentStart,
    SubagentEnd,
    /// The first line of a new transcript generation, where it starts
    /// nothing itself.
    Generation,
    /// The first event after a run end, where the span's first line
    /// starts nothing itself.
    AfterRunEnd,
}

impl Start {
    /// The start's name as the landmark list shows it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Writer => "writer_start",
            Self::UserTurn => "user_turn",
            Self::ToolTurn => "tool_turn",
            Self::Turn => "turn",
            Self::Compaction => "compaction",
            Self::SubagentStart => "subagent_start",
            Self::SubagentEnd => "subagent_end",
            Self::Generation => "transcript_generation",
            Self::AfterRunEnd => "after_run_end",
        }
    }
}

/// A span: a contiguous range of one run's events in one writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub run: RunKey,
    pub writer: WriterId,
    pub from: Seq,
    pub to: Seq,
    pub start: Start,
    pub closed: bool,
}

/// A span as read off its writer's log.
struct Taken {
    span: Span,
    /// The place its writer had reached at its first line, or, while it
    /// holds none, at the last line before it.
    reached: LinePlace,
    /// Whether it holds a transcript line.
    lined: bool,
    /// Whether it starts only because its writer's line numbers skip some
    /// there: it is part of the span before it unless another writer's
    /// comes between the two.
    skipped: bool,
}

impl Taken {
    /// Where it stands among all spans: in its run's, by the place its
    /// writer had reached when it started, which keeps each writer's in
    /// the order of its events.
    fn place(&self) -> (&RunKey, LinePlace, WriterId, Seq) {
        let span = &self.span;

        (&span.run, self.reached, span.writer, span.from)
    }
}

/// One writer's log as its spans are read off it, an event at a time.
pub(crate) struct WriterSpans {
    writer: WriterId,
    run: RunKey,
    done: Vec<Taken>,
    open: Option<Taken>,
    /// The place of the last line read.
    line: Option<LinePlace>,
    /// The place of that line, or of one before it that stands later, so
    /// its spans keep the order of its events.
    reached: LinePlace,
    ended: bool,
}

impl WriterSpans {
    /// Of `writer`, whose first line naming a run names `run`.
    pub(crate) fn new(writer: WriterId, run: RunKey) -> Self {
        Self {
            writer,
            run,
            done: Vec::new(),
            open: None,
            line: None,
            reached: LinePlace::default(),
            ended: false,
        }
    }
}

/// Whether the line at `now` starts a transcript generation after the one
/// at `last`: it says another, or goes back within one.
fn starts_generation(now: LinePlace, last: LinePlace) -> bool {
    now.generation != last.generation || now.number <= last.number
}

/// The spans of the writers taken so far, and what the logs say that a
/// single line does not.
pub(crate) struct Spans {
    /// The calls that continued a subagent.
    continuing: BTreeSet<String>,
    /// The lines that end a subagent, as the logs alone tell.
    subagent_ends: BTreeSet<Address>,
    /// The events a run end names as a run's last.
    lasts: BTreeSet<Address>,
    spans: Vec<Taken>,
}

impl Spans {
    /// Of the logs that `index` took in whole and the recorded run ends
    /// `ends`, with no writer's spans taken yet.
    pub(crate) fn new(index: &Index, ends: &[RunEnd]) -> Self {
        Self {
            continuing: index.continuing().cloned().collect(),
            subagent_ends: index.subagent_ends().collect(),
            lasts: ends.iter().map(|e| e.last).collect(),
            spans: Vec::new(),
        }
    }

    /// Why the event at `address` saying `marks` starts a span, if it
    /// does.
    fn starts(&self, address: Address, marks: &Marks) -> Option<Start> {
        let continues = marks
            .message_calls
            .iter()
            .any(|c| self.continuing.contains(c));
        match marks.turn {
            Some(Turn::User) => Some(Start::UserTurn),
            Some(Turn::Tool) => Some(Start::ToolTurn),
            Some(Turn::Typed | Turn::Delegated) => Some(Start::Turn),
            None if marks.compaction => Some(Start::Compaction),
            None if continues || !marks.subagent_calls.is_empty() => Some(Start::SubagentStart),
            None if self.subagent_ends.contains(&address) => Some(Start::SubagentEnd),
            None => None,
        }
    }

    /// Takes in the next event of the writer `read` reads.
    pub(crate) fn take(&self, read: &mut WriterSpans, seq: Seq, marks: &Marks) {
        let address = Address::new(read.writer, seq);
        let moved = marks.run.as_ref().is_some_and(|r| *r != read.run);
        if let Some(named) = &marks.run {
            read.run = named.clone();
        }
        let numbers = marks.line.zip(read.line);
        let again = numbers.is_some_and(|(now, last)| starts_generation(now, last));
        let skips = numbers.is_some_and(|(now, last)| now.number.saturating_sub(last.number) > 1);
        let ended = read.ended;
        let span_boundary = if moved {
            Some(Start::Writer)
        } else if ended {
            Some(Start::AfterRunEnd)
        } else if again {
            Some(Start::Generation)
        } else {
            None
        };
        let start = self.starts(address, marks).or(span_boundary);
        // Whether another writer holds a line skipped shows only once
        // every log is read.
        let skipped = skips && start.is_none() && read.open.as_ref().is_some_and(|o| o.lined);
        let start = start.or(skipped.then_some(Start::Writer));
        read.line = marks.line.or(read.line);
        read.reached = read.reached.max(marks.line.unwrap_or_default());
        read.ended = self.lasts.contains(&address);
        // A span with no line yet takes the start of its first, unless a
        // run end closed it.
        let split = match (&mut read.open, start) {
            (None, _) => true,
            (Some(o), Some(_)) if o.lined || moved || ended => true,
            (Some(o), Some(start)) => {
                o.span.start = start;
                false
            }
            (Some(_), None) => false,
        };
        if split {
            read.done.extend(read.open.take());
        }
        let o = read.open.get_or_insert_with(|| Taken {
            span: Span {
                run: read.run.clone(),
                writer: read.writer,
                from: seq,
                to: seq,
                start: start.unwrap_or(Start::Writer),
                closed: false,
            },
            reached: LinePlace::default(),
            lined: false,
            skipped,
        });
        o.span.to = seq;
        if !o.lined {
            o.reached = read.reached;
        }
        o.lined |= marks.line.is_some();
    }

    /// Keeps the spans of a writer read to its end.
    pub(crate) fn finish(&mut self, read: WriterSpans) {
        self.spans.extend(read.done);
        self.spans.extend(read.open);
    }

    /// Every span, closed where a run end or a later span says, in run
    /// order and then the order of their lines, a writer's in the order
    /// of its events.
    pub(crate) fn arranged(mut self) -> Vec<Span> {
        self.spans.sort_by(|a, b| a.place().cmp(&b.place()));
        let mut spans: Vec<Span> = Vec::new();
        for Taken { span, skipped, .. } in self.spans {
            match spans.last_mut() {
                // No other writer's span comes between the two, so none
                // holds a line skipped.
                Some(before) if skipped && before.writer == span.writer => before.to = span.to,
                _ => spans.push(span),
            }
        }
        let mut last_of_run: BTreeMap<RunKey, usize> = BTreeMap::new();
        for (i, span) in spans.iter().enumerate() {
            last_of_run.insert(span.run.clone(), i);
        }
        for (i, span) in spans.iter_mut().enumerate() {
            span.closed = last_of_run.get(&span.run) != Some(&i)
                || self.lasts.contains(&Address::new(span.writer, span.to));
        }

        spans
    }
}

/// The spans of every run the `logs` hold, closed where `ends` or a
/// later span say, in run order and then the order of their lines: what
/// reading the store page by page must come to.
#[cfg(test)]
pub(crate) fn derive(logs: &[Log], ends: &[RunEnd]) -> Vec<Span> {
    let mut spans = Spans::new(&Index::of(logs), ends);
    for log in logs {
        let Some(run) = log.events.iter().find_map(|(_, m)| m.run.clone()) else {
            continue;
        };
        let mut read = WriterSpans::new(log.writer, run);
        for (seq, marks) in &log.events {
            spans.take(&mut read, *seq, marks);
        }
        spans.finish(read);
    }

    spans.arranged()
}

#[cfg(test)]
pub(crate) mod tests;
