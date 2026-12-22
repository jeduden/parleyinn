//! A run's spans (LMK-01), derived from the record alone (I10): in each
//! writer, a new span starts at each user turn, each turn a run's tool
//! call supplied, each compaction, each subagent start and end, each new
//! transcript generation and after a run end. A span is open while its
//! run has no later span and no run end names its last event. Nothing
//! here reads a file, a clock or randomness.

use std::collections::{BTreeMap, BTreeSet};

use record::id::{Address, Seq, WriterId};

use crate::event_marks::{Answer, Marks, Turn};
use crate::run::RunKey;
use crate::run_end::RunEnd;

/// What one writer's log says, in seq order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    pub writer: WriterId,
    pub events: Vec<(Seq, Marks)>,
}

/// Why a span starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// The first of its run's events in its writer.
    Writer,
    UserTurn,
    ToolTurn,
    Compaction,
    SubagentStart,
    SubagentEnd,
    Generation,
    /// The first event after a run end.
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
    /// The first line number its writer holds of its run.
    first_line: u64,
    /// Whether it holds a transcript line.
    lined: bool,
}

/// What the logs say that a single line does not.
struct Across {
    /// The calls that continued a subagent.
    continuing: BTreeSet<String>,
    /// The lines a run end names as having ended a subagent's run.
    ended_by: BTreeSet<Address>,
    /// The events a run end names as a run's last.
    lasts: BTreeSet<Address>,
}

impl Across {
    fn of(logs: &[Log], ends: &[RunEnd]) -> Self {
        let continuing = logs
            .iter()
            .flat_map(|log| &log.events)
            .filter_map(|(_, marks)| match &marks.answer {
                Some(Answer::Started {
                    call,
                    continued: true,
                    ..
                }) => Some(call.clone()),
                _ => None,
            })
            .collect();

        Self {
            continuing,
            ended_by: ends.iter().filter_map(|e| e.ended_by).collect(),
            lasts: ends.iter().map(|e| e.last).collect(),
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
            None if marks.compaction => Some(Start::Compaction),
            None if continues || !marks.subagent_calls.is_empty() => Some(Start::SubagentStart),
            None if matches!(marks.answer, Some(Answer::Report { .. }))
                || self.ended_by.contains(&address) =>
            {
                Some(Start::SubagentEnd)
            }
            None => None,
        }
    }

    /// The spans of one writer's log, each run's first line number with
    /// each; none for a writer whose lines name no run.
    fn writer(&self, log: &Log) -> Vec<(u64, Span)> {
        let Some(mut run) = log.events.iter().find_map(|(_, f)| f.run.clone()) else {
            return Vec::new();
        };
        let mut done = Vec::new();
        let mut open: Option<Open> = None;
        let (mut line, mut ended) = (None, false);
        for (seq, marks) in &log.events {
            let address = Address::new(log.writer, *seq);
            let moved = marks.run.as_ref().is_some_and(|r| *r != run);
            if let Some(named) = &marks.run {
                run = named.clone();
            }
            let again = marks.line.zip(line).is_some_and(|(now, last)| now <= last);
            let start = if moved {
                Some(Start::Writer)
            } else if ended {
                Some(Start::AfterRunEnd)
            } else if again {
                Some(Start::Generation)
            } else {
                self.starts(address, marks)
            };
            line = marks.line.or(line);
            ended = self.lasts.contains(&address);
            // A span with no line yet takes the start of its first.
            let split = match (&mut open, start) {
                (None, _) => true,
                (Some(o), Some(start)) if o.lined || moved => start != Start::Writer || moved,
                (Some(o), Some(start)) => {
                    o.span.start = start;
                    false
                }
                (Some(_), None) => false,
            };
            if split {
                done.extend(open.take().map(|o| (o.first_line, o.span)));
            }
            let o = open.get_or_insert_with(|| Open {
                span: Span {
                    run: run.clone(),
                    writer: log.writer,
                    from: *seq,
                    to: *seq,
                    start: start.unwrap_or(Start::Writer),
                    closed: false,
                },
                first_line: 0,
                lined: false,
            });
            o.span.to = *seq;
            o.lined |= marks.line.is_some();
            if o.first_line == 0 {
                o.first_line = marks.line.unwrap_or(0);
            }
        }
        done.extend(open.map(|o| (o.first_line, o.span)));

        done
    }
}

/// The spans of every run the `logs` hold, closed where `ends` or a
/// later span say, in run order and then the order of their lines.
#[must_use]
pub fn derive(logs: &[Log], ends: &[RunEnd]) -> Vec<Span> {
    let across = Across::of(logs, ends);
    let mut spans: Vec<(u64, Span)> = logs.iter().flat_map(|log| across.writer(log)).collect();
    spans.sort_by(|(a_line, a), (b_line, b)| {
        (&a.run, a_line, a.writer, a.from).cmp(&(&b.run, b_line, b.writer, b.from))
    });
    let mut last_of_run: BTreeMap<RunKey, usize> = BTreeMap::new();
    for (i, (_, span)) in spans.iter().enumerate() {
        last_of_run.insert(span.run.clone(), i);
    }

    spans
        .into_iter()
        .enumerate()
        .map(|(i, (_, mut span))| {
            span.closed = last_of_run.get(&span.run) != Some(&i)
                || across.lasts.contains(&Address::new(span.writer, span.to));
            span
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
