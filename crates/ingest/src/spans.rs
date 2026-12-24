//! A run's spans (LMK-01), derived from the record alone (I10): in each
//! writer, a new span starts at each turn, each compaction, each
//! subagent start and end, each new transcript generation and after a
//! run end. What its first line itself starts names it, and only where
//! that is nothing, the boundary it falls on: so a turn has one name
//! whether or not a run end was recorded before it. A span is open while
//! its run has no later span and no run end names its last event. Nothing
//! here reads a file, a clock or randomness.

use std::collections::{BTreeMap, BTreeSet};

use record::id::{Address, Seq, WriterId};

use crate::event_marks::{Answer, Marks, Turn};
use crate::run::RunKey;
use crate::run_end::RunEnd;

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
    /// The first of its run's events in its writer, where its first line
    /// starts nothing itself.
    Writer,
    UserTurn,
    ToolTurn,
    /// A turn whose first line does not show who supplied its input:
    /// typed input the record does not call the user's, or a subagent's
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

/// One writer's span still being read.
struct Open {
    span: Span,
    /// The highest line number its writer had read by its first line, or
    /// has so far while it holds none.
    reached: u64,
    /// Whether it holds a transcript line.
    lined: bool,
}

/// One writer's log as its spans are read off it, an event at a time.
pub(crate) struct WriterSpans {
    writer: WriterId,
    run: RunKey,
    done: Vec<(u64, Span)>,
    open: Option<Open>,
    line: Option<u64>,
    /// The highest line number read: a new transcript generation goes
    /// back to an earlier line, and this never does.
    reached: u64,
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
            reached: 0,
            ended: false,
        }
    }
}

/// The spans of the writers taken so far, and what their logs say that a
/// single line does not.
pub(crate) struct Spans {
    /// The calls that continued a subagent.
    continuing: BTreeSet<String>,
    /// The calls an `Agent` tool call made: only their results report a
    /// subagent (REC-02).
    agent_calls: BTreeSet<String>,
    /// The lines a run end names as having ended a subagent's run.
    ended_by: BTreeSet<Address>,
    /// The events a run end names as a run's last.
    lasts: BTreeSet<Address>,
    /// Each span with the highest line number its writer had reached when
    /// it started: it orders the spans of a run's writers, and keeps each
    /// writer's in the order of its events.
    spans: Vec<(u64, Span)>,
}

impl Spans {
    pub(crate) fn new(ends: &[RunEnd]) -> Self {
        Self {
            continuing: BTreeSet::new(),
            agent_calls: BTreeSet::new(),
            ended_by: ends.iter().filter_map(|e| e.ended_by).collect(),
            lasts: ends.iter().map(|e| e.last).collect(),
            spans: Vec::new(),
        }
    }

    /// Takes in what one event says of other writers' spans; every
    /// writer's, before any is [taken](Self::take).
    pub(crate) fn note(&mut self, marks: &Marks) {
        self.agent_calls
            .extend(marks.subagent_calls.iter().cloned());
        if let Some(Answer::Started {
            call,
            continued: true,
            ..
        }) = &marks.answer
        {
            self.continuing.insert(call.clone());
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
            None if matches!(&marks.answer, Some(Answer::Report { call, .. })
                    if self.agent_calls.contains(call))
                || self.ended_by.contains(&address) =>
            {
                Some(Start::SubagentEnd)
            }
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
        let again = marks
            .line
            .zip(read.line)
            .is_some_and(|(now, last)| now <= last);
        let ended = read.ended;
        let boundary = if moved {
            Some(Start::Writer)
        } else if ended {
            Some(Start::AfterRunEnd)
        } else if again {
            Some(Start::Generation)
        } else {
            None
        };
        let start = self.starts(address, marks).or(boundary);
        read.line = marks.line.or(read.line);
        read.reached = read.reached.max(marks.line.unwrap_or(0));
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
            read.done
                .extend(read.open.take().map(|o| (o.reached, o.span)));
        }
        let o = read.open.get_or_insert_with(|| Open {
            span: Span {
                run: read.run.clone(),
                writer: read.writer,
                from: seq,
                to: seq,
                start: start.unwrap_or(Start::Writer),
                closed: false,
            },
            reached: 0,
            lined: false,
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
        self.spans.extend(read.open.map(|o| (o.reached, o.span)));
    }

    /// Every span, closed where a run end or a later span says, in run
    /// order and then the order of their lines, a writer's in the order
    /// of its events.
    pub(crate) fn arranged(mut self) -> Vec<Span> {
        self.spans.sort_by(|(a_line, a), (b_line, b)| {
            (&a.run, a_line, a.writer, a.from).cmp(&(&b.run, b_line, b.writer, b.from))
        });
        let mut last_of_run: BTreeMap<RunKey, usize> = BTreeMap::new();
        for (i, (_, span)) in self.spans.iter().enumerate() {
            last_of_run.insert(span.run.clone(), i);
        }

        let lasts = self.lasts;
        self.spans
            .into_iter()
            .enumerate()
            .map(|(i, (_, mut span))| {
                span.closed = last_of_run.get(&span.run) != Some(&i)
                    || lasts.contains(&Address::new(span.writer, span.to));
                span
            })
            .collect()
    }
}

/// The spans of every run the `logs` hold, closed where `ends` or a
/// later span say, in run order and then the order of their lines: what
/// reading the store page by page must come to.
#[cfg(test)]
pub(crate) fn derive(logs: &[Log], ends: &[RunEnd]) -> Vec<Span> {
    let mut spans = Spans::new(ends);
    for (_, marks) in logs.iter().flat_map(|log| &log.events) {
        spans.note(marks);
    }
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
