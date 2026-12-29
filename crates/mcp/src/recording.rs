//! What a recall leaves in the record (RCL-07, RCL-08) and what the
//! caller logs of it (I6).
//!
//! Every call that returns an envelope appends a recall event to the
//! device seat's writer: provenance `assistant`, the tool, the call's
//! arguments as redacted, the run and scope it was served in and the
//! addresses it returned. The event carries no `text`, so the search
//! index holds nothing of it and a search never echoes an earlier
//! query. A call whose event cannot be appended is served all the
//! same (I9) and noted, so the caller counts and audits it.
//!
//! A writer label is assigned by a structural event in the same
//! writer, the first time a call names one that has none
//! ([`administration::label`]).

use std::collections::{BTreeMap, BTreeSet};

use administration::join::NoRunSeat;
use key::random::{OsEntropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::WriterId;
use record::range::Label;
use serde_json::{Value, json};
use store::NewEvent;

use crate::refusal::Refusal;
use crate::{Served, Server, Unread};

/// Removes secrets from a text (SEC-08): the text with its secrets
/// replaced, the rule of each replacement, and whether the redaction
/// scan limit was reached, when a marker stands for the whole text.
pub type Redact = Box<dyn Fn(&str) -> (String, Vec<String>, bool)>;

/// What records the recalls of a server.
pub struct RecallWriter {
    /// The device seat's writer, which the recall events go to.
    pub writer: WriterId,
    /// Removes secrets from a text before it is written (SEC-08); none
    /// while the redaction patterns are unknown, when nothing is
    /// written.
    pub redact: Option<Redact>,
}

/// What a call came to that the caller logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The tool stopped at its per-call cap and returned a cursor
    /// (RCL-03).
    Truncated(&'static str),
    /// The call's recall scope extends past the calling run (RCL-05).
    Extended {
        tool: &'static str,
        scope: &'static str,
    },
    /// The call's recall event could not be appended (RCL-07).
    NotRecorded(&'static str),
    /// The call was refused because its scope is not one this server
    /// serves (RCL-04, RCL-05).
    ScopeRefused(&'static str),
    /// The call was refused because the record has no event inside the
    /// range it asked for, though later ones exist (RCL-04).
    RecordGap(&'static str),
    /// The call was refused because the writer labels could not be read
    /// or assigned: the store failed, which is no missing label (RCL-08,
    /// I6). The cause is kept for the log.
    LabelsFailed { tool: &'static str, cause: String },
    /// The call was refused because `what` could not be read (OPS-01,
    /// I6). The cause is kept for the log; the answer never holds it
    /// (RCL-04).
    Unread {
        tool: &'static str,
        what: Unread,
        cause: String,
    },
    /// A search was served without an event its text matched, whose trust
    /// level or quarantine could not be derived, so its hits may fall
    /// short: once a search, with the first cause for the log (RCL-06,
    /// I6).
    HitLeftOut { tool: &'static str, cause: String },
    /// The call passed over these joins, each once: they add its run, or
    /// another run it counts, no seat (LANE-23, I6, I8).
    JoinsLeftOut {
        tool: &'static str,
        joins: BTreeSet<NoRunSeat>,
    },
    /// A pin candidate was refused for the reason given (PIN-02, I6).
    PinCandidateRefused(&'static str),
    /// A pin candidate's event could not be appended (PIN-02, I6).
    PinCandidateNotRecorded,
    /// A run's join request was refused for the reason given (LANE-23,
    /// I6).
    JoinRefused(&'static str),
    /// A join its principal asked for had not taken effect while the
    /// run's join request waited (LANE-23, I6).
    JoinNotYet,
    /// The record could not be read for a run's join request (LANE-23,
    /// I6). The cause is kept for the log.
    JoinUnread(String),
    /// A secret was redacted from the call's arguments before they were
    /// recorded, by the rule named (SEC-08).
    Redacted(String),
    /// The redaction scan limit was reached on a text of the call's
    /// arguments, so a marker stands for the text in what was recorded;
    /// once per text (SEC-08, I6).
    RedactionLimited,
}

impl Note {
    /// Whether it tells of a failure: something kept the caller from what
    /// it asked for, be it a read or the writer labels that failed, a
    /// missing range or a hit left out. The node failed whoever asked, so
    /// a failure is audited for the principal's own reading at a terminal
    /// too (OPS-01, I6). So are joins left out: they cost the caller
    /// nothing, yet each is counted whoever reads. Every other note is about an agent's recall
    /// alone, its cap, its scope, its recall event or its redactions, or
    /// about its pin candidate or its join request. This decides nothing for
    /// an agent's call: the MCP server audits each of its notes, a refused
    /// join request included (LANE-23, I6).
    #[must_use]
    pub fn is_failure(&self) -> bool {
        matches!(
            self,
            Self::Unread { .. }
                | Self::HitLeftOut { .. }
                | Self::JoinsLeftOut { .. }
                | Self::LabelsFailed { .. }
                | Self::RecordGap(_)
                | Self::JoinUnread(_)
        )
    }
}

/// The recall event of `content`, under a key of its own.
fn recall_event(content: Value) -> Option<NewEvent> {
    let key = draw(&mut OsEntropy).ok()?;

    Some(NewEvent {
        kind: EventKind::Recall,
        provenance: Provenance::Assistant,
        content,
        commitment_key: CommitmentKey::from_bytes(key),
        transcript_timestamp: None,
    })
}

/// What redacting the texts of one call found: the rule of each
/// redaction, and how many texts reached the redaction scan limit.
#[derive(Default)]
struct Found {
    rules: Vec<String>,
    limited: usize,
}

/// A redaction of one text: the text, the rule of each redaction, and
/// whether the redaction scan limit was reached.
type Scrubbed = (String, Vec<String>, bool);

/// `text` redacted by `redact`, what it found added to `found`.
fn scrub(text: &str, redact: &dyn Fn(&str) -> Scrubbed, found: &mut Found) -> String {
    let (out, rules, limited) = redact(text);
    found.rules.extend(rules);
    found.limited += usize::from(limited);

    out
}

/// `value` with every text in it redacted by `redact`, what it found
/// added to `found`.
fn redacted(value: &Value, redact: &dyn Fn(&str) -> Scrubbed, found: &mut Found) -> Value {
    match value {
        Value::String(text) => Value::String(scrub(text, redact, found)),
        Value::Array(items) => items.iter().map(|v| redacted(v, redact, found)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, v)| (scrub(name, redact, found), redacted(v, redact, found)))
            .collect(),
        other => other.clone(),
    }
}

impl Server {
    /// Appends the recall event of `tool` called with `arguments` under
    /// `run`, which returned `served`; notes it when it cannot.
    pub(crate) fn record(
        &mut self,
        tool: &'static str,
        arguments: &Value,
        run: Option<&str>,
        served: &Served,
    ) {
        let Some(recall_writer) = &self.recall_writer else {
            return;
        };
        let writer = recall_writer.writer;
        let mut found = Found::default();
        let event = recall_writer.redact.as_deref().and_then(|redact| {
            let content = json!({
                "tool": tool,
                "arguments": redacted(arguments, redact, &mut found),
                "run": run,
                "scope": served.scope.map(crate::scope::RecallScope::as_str),
                "returned": served.envelope.items.iter().map(|i| i.address.as_str()).collect::<Vec<_>>(),
                "truncated": served.envelope.truncated,
            });

            recall_event(content)
        });
        let appended = event.is_some_and(|event| self.store.append(writer, &[event]).is_ok());
        let mut notes = self.notes.borrow_mut();
        notes.extend(found.rules.into_iter().map(Note::Redacted));
        notes.extend((0..found.limited).map(|_| Note::RedactionLimited));
        if !appended {
            notes.push(Note::NotRecorded(tool));
        }
    }

    /// The writer labels the device seat assigned (RCL-08), read for
    /// `tool`.
    pub(crate) fn labels(&self, tool: &'static str) -> Result<BTreeMap<WriterId, Label>, Refusal> {
        // A server that assigns no label knows none.
        let Some(device) = self.labeller else {
            return Ok(BTreeMap::new());
        };

        self.store
            .writer_labels(device)
            .map_err(|e| self.labels_failed(tool, &e))
    }

    /// Assigns a label to each writer that has none, when this server
    /// may.
    pub(crate) fn assign_labels(&mut self, tool: &'static str) -> Result<(), Refusal> {
        let Some(device) = self.labeller else {
            return Ok(());
        };

        administration::label::assign_missing(&mut self.store, device, &mut OsEntropy)
            .map(drop)
            .map_err(|e| self.labels_failed(tool, &e))
    }

    /// Notes why the labels `tool` needs failed, and answers it as what
    /// it is, never as a label no writer has.
    fn labels_failed(&self, tool: &'static str, cause: &dyn std::fmt::Display) -> Refusal {
        self.notes.borrow_mut().push(Note::LabelsFailed {
            tool,
            cause: cause.to_string(),
        });

        crate::NO_LABELS.into()
    }
}

#[cfg(test)]
mod tests;
