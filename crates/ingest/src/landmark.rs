//! Landmarks (LMK-02): the structural headline of a span, derived from
//! the record alone (I10). It counts the span's events by kind and the
//! tool results the harness marks as errors, and names the tools called
//! and the files the harness's own file tools were given. It carries no
//! text of an event: each name is sanitized as a structural field
//! (LMK-03), and a quarantined event counts and names nothing (LMK-04).
//! Nothing here reads a file, a clock or randomness.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use administration::origin::DeviceKeys;
use administration::quarantine::Quarantine;
use provenance::structural_field::{DEFAULT_LIMIT, sanitize};
use record::event::EventKind;
use record::id::{Address, WriterId};
use serde_json::Value;
use store::Store;

use crate::event_marks::Marks;
use crate::spans::{Span, Start};
use crate::{IngestError, in_time};

/// The harness's own tools that take a file, each with the input that
/// names it.
const FILE_TOOLS: [(&str, &str); 5] = [
    ("Edit", "file_path"),
    ("MultiEdit", "file_path"),
    ("NotebookEdit", "notebook_path"),
    ("Read", "file_path"),
    ("Write", "file_path"),
];

/// The most tools, and the most files, one landmark names (LMK-02).
pub const MOST_NAMES: usize = 16;

/// The most characters the tools, and the files, one landmark names may
/// take together (LMK-02). At least one name always fits.
pub const MOST_CHARACTERS: usize = 800;

/// Sanitized names, each with the calls that gave it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Names(BTreeMap<String, u64>);

impl Names {
    fn add(&mut self, name: &str) {
        let name = sanitize(name, DEFAULT_LIMIT).as_str().to_owned();
        *self.0.entry(name).or_default() += 1;
    }

    /// The names a landmark shows, the most called first and then in byte
    /// order, and how many it leaves out.
    fn shown(&self) -> Shown {
        let mut names: Vec<(String, u64)> = self.0.iter().map(|(n, c)| (n.clone(), *c)).collect();
        names.sort_by_key(|(_, calls)| Reverse(*calls));
        let mut characters = 0;
        let fitting = names
            .iter()
            .take(MOST_NAMES)
            .take_while(|(name, _)| {
                characters += name.len();
                characters <= MOST_CHARACTERS
            })
            .count();
        let left_out = names.split_off(fitting).len();

        Shown { names, left_out }
    }
}

/// The names a landmark shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    /// Each with its calls.
    pub names: Vec<(String, u64)>,
    /// How many more there are.
    pub left_out: usize,
}

/// The landmark of one span.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Landmark {
    events: BTreeMap<EventKind, u64>,
    tools: Names,
    files: Names,
    /// The tool results the harness marks as errors.
    pub errors: u64,
    /// The events among them whose content a purge erased.
    pub purged: u64,
    /// The quarantined events among its events.
    pub quarantined: usize,
}

impl Landmark {
    /// How many events of each kind the span holds.
    pub fn events(&self) -> impl Iterator<Item = (&'static str, u64)> {
        self.events.iter().map(|(kind, n)| (kind.as_str(), *n))
    }

    /// The tools called, with their calls.
    #[must_use]
    pub fn tools(&self) -> Shown {
        self.tools.shown()
    }

    /// The files the harness's own file tools were given.
    #[must_use]
    pub fn files(&self) -> Shown {
        self.files.shown()
    }

    /// Takes in an event of `kind` holding `content`, none once a purge
    /// erased it; one that is `quarantined` only counts (LMK-04).
    fn take(&mut self, kind: EventKind, content: Option<&Value>, quarantined: bool) {
        *self.events.entry(kind).or_default() += 1;
        self.quarantined += usize::from(quarantined);
        if kind != EventKind::TranscriptLine {
            return;
        }
        let line = content
            .and_then(|c| c["text"].as_str())
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .unwrap_or_default();
        let blocks = line["message"]["content"].as_array();
        let blocks = blocks.map_or(&[][..], Vec::as_slice);
        match line["type"].as_str() {
            Some("user") => {
                let failed = |b: &&Value| b["type"] == "tool_result" && b["is_error"] == true;
                self.errors += blocks.iter().filter(failed).count() as u64;
            }
            Some("assistant") if !quarantined => blocks.iter().for_each(|b| self.call(b)),
            _ => {}
        }
    }

    /// Names the tool, and the file, of the tool call `block`, if it is
    /// one.
    fn call(&mut self, block: &Value) {
        let Some(tool) = block["name"]
            .as_str()
            .filter(|_| block["type"] == "tool_use")
        else {
            return;
        };
        self.tools.add(tool);
        let named = FILE_TOOLS.iter().find(|(name, _)| *name == tool);
        if let Some(path) = named.and_then(|(_, input)| block["input"][input].as_str()) {
            self.files.add(path);
        }
    }
}

/// How many events one read takes, and so how many are read between two
/// looks at the deadline.
const PAGE: u32 = 256;

/// The landmark of `span`, its events read from `store` a page at a time.
///
/// # Errors
///
/// Fails when the store cannot be read, `quarantine` cannot tell whether
/// it holds an event, or the deadline has `passed`, which is looked at
/// before each page.
pub fn read(
    store: &Store,
    span: &Span,
    quarantine: &Quarantine<'_>,
    passed: &dyn Fn() -> bool,
) -> Result<Landmark, IngestError> {
    let mut landmark = Landmark::default();
    let mut after = span.from.get() - 1;
    while after < span.to.get() {
        in_time(passed)?;
        let left = u32::try_from(span.to.get() - after).unwrap_or(PAGE);
        let mut unread = None;
        let last = store.visit_page(
            span.writer,
            after,
            left.min(PAGE),
            &|_, _| true,
            &mut |event| {
                let header = &event.link.header;
                landmark.purged += u64::from(event.erased());
                match quarantine.holds(header.address) {
                    Ok(held) => landmark.take(header.kind, event.content.as_ref(), held),
                    Err(e) => unread = Some(e),
                }
            },
        )?;
        if let Some(e) = unread {
            return Err(IngestError::Admin(e));
        }
        let Some(last) = last else {
            break;
        };
        after = last.get();
    }

    Ok(landmark)
}

/// Each of `spans`, as [`crate::run_end::spans`] arranges them, with the
/// turn of its run it lies in, counted from 1; none before the first.
#[must_use]
pub fn with_turns(spans: Vec<Span>) -> Vec<(Span, Option<u64>)> {
    let mut run = None;
    let mut turn = 0;
    spans
        .into_iter()
        .map(|span| {
            if run.as_ref() != Some(&span.run) {
                run = Some(span.run.clone());
                turn = 0;
            }
            let starts = matches!(span.start, Start::UserTurn | Start::ToolTurn | Start::Turn);
            turn += u64::from(starts);

            (span, (turn > 0).then_some(turn))
        })
        .collect()
}

/// How many events are read at a time of a log until one names its
/// harness session: its first lines nearly always do.
const NAMING: u32 = 8;

/// The harness session the first line of `writer`'s log that names one
/// names; none when no line does.
fn harness_session(
    store: &Store,
    writer: WriterId,
    passed: &dyn Fn() -> bool,
) -> Result<Option<String>, IngestError> {
    let mut named = None;
    let mut after = 0;
    while named.is_none() {
        in_time(passed)?;
        let last = store.visit_page(writer, after, NAMING, &|_, _| true, &mut |event| {
            if named.is_none() {
                let marks = Marks::of(event.link.header.kind, event.content.as_ref());
                named = marks.run.map(|run| run.harness_session);
            }
        })?;
        let Some(last) = last else {
            break;
        };
        after = last.get();
    }

    Ok(named)
}

/// The writers of every log of the harness sessions the runs of `wanted`
/// are of, those of `wanted` included.
///
/// Opening each log a node holds would take longer with each run it ever
/// recorded, so [`Store::ingested_runs`] says which logs to open: ingest
/// adds a log to it before the log's first event. It is no part of the
/// record, so where it says nothing of a log, that log's own lines do
/// (I10), and no landmark is lost with a row. A log no line of which names
/// a harness session is left out: it has no span, as [`crate::run_end::spans`]
/// takes a log's run from its lines too.
fn of_same_harness_sessions(
    store: &Store,
    keys: &DeviceKeys,
    wanted: &BTreeSet<WriterId>,
    passed: &dyn Fn() -> bool,
) -> Result<BTreeSet<WriterId>, IngestError> {
    let mut logs: BTreeMap<WriterId, String> = store
        .ingested_runs()?
        .into_iter()
        .map(|run| (run.writer, run.harness_session))
        .collect();
    let untold = |writer| !logs.contains_key(&writer);
    for writer in crate::run_end::run_writers(store, keys, &untold)? {
        let named = harness_session(store, writer, passed)?;
        logs.extend(named.map(|named| (writer, named)));
    }
    let of_wanted: BTreeSet<&String> = logs
        .iter()
        .filter(|(writer, _)| wanted.contains(writer))
        .map(|(_, named)| named)
        .collect();

    Ok(logs
        .iter()
        .filter(|(_, named)| of_wanted.contains(named))
        .map(|(writer, _)| *writer)
        .collect())
}

/// The closed spans of the runs `writers` record, with the turn each lies
/// in: each run's newest first, in run order. What one run's line says
/// bears on another's spans, so they are derived from every log of the
/// harness sessions of those runs, and from no other.
///
/// # Errors
///
/// Fails when the store cannot be read or the deadline has `passed`.
pub fn closed_spans(
    store: &Store,
    keys: &DeviceKeys,
    writers: &BTreeSet<WriterId>,
    passed: &dyn Fn() -> bool,
) -> Result<Vec<(Span, Option<u64>)>, IngestError> {
    let beside = of_same_harness_sessions(store, keys, writers, passed)?;
    let ends = crate::run_end::recorded(store, keys, passed)?.ends;
    let read = crate::run_end::spans(store, keys, &ends, Some(&beside), passed)?;
    let mut spans = with_turns(read.spans);
    spans.reverse();
    // A stable sort keeps each run's newest first.
    spans.sort_by(|(a, _), (b, _)| a.run.cmp(&b.run));
    spans.retain(|(span, _)| span.closed && writers.contains(&span.writer));

    Ok(spans)
}

/// The position in `spans` of the one that holds `address`.
#[must_use]
pub fn holding(spans: &[(Span, Option<u64>)], address: Address) -> Option<usize> {
    spans
        .iter()
        .position(|(s, _)| s.writer == address.writer && (s.from..=s.to).contains(&address.seq))
}

#[cfg(test)]
mod tests;
