//! What `parinn mcp`, and a CLI verb whose output is not a terminal,
//! leave of a recall beyond the envelope (RCL-03,
//! RCL-04, RCL-05, RCL-07, SEC-08, I6): the writer that appends each
//! recall event with its arguments redacted, and the audit entries for a
//! call cut at its cap, one whose scope extends past its run, one
//! refused for its scope, a gap, or what could not be read (OPS-01),
//! and one that went unrecorded; and those for a refused pin candidate or
//! join request. A verb at a terminal leaves an entry of a failure alone.

use std::collections::BTreeSet;
use std::io::Write;
use std::num::NonZeroUsize;

use administration::home::Home;
use administration::join::NoRunSeat;
use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use redaction::Redactor;
use store::Store;

use crate::{Context, settings};

/// The redactor the MCP server writes by: none while a settings layer
/// fails, as nothing may be written without the redaction patterns it
/// names (SEC-08); the refusal is audited.
pub(crate) fn redactor(
    ctx: &Context,
    in_force: &settings::InForce,
    stderr: &mut dyn Write,
) -> Option<Redactor> {
    if in_force.loaded.principal_layer_failed() {
        crate::refuse_ingest(ctx, stderr);
        return None;
    }

    crate::redactor(ctx, &in_force.resolved.settings, stderr).ok()
}

/// What records the MCP server's recalls (RCL-07): in the device seat's
/// writer, their arguments redacted by `redactor`; where none is known,
/// no recall is recorded.
pub(crate) fn recall_writer(
    device_writer: record::id::WriterId,
    redactor: Option<Redactor>,
) -> mcp::RecallWriter {
    mcp::RecallWriter {
        writer: device_writer,
        redact: redactor.map(|redactor| -> mcp::recording::Redact {
            Box::new(move |text| {
                let redacted = redactor.redact_text(text);
                let rules = redacted.rules.iter().map(str::to_owned).collect();
                (redacted.text, rules, redacted.limited)
            })
        }),
    }
}

/// The server a CLI verb reads through. Where its output is not a
/// terminal, the verb is a recall tool (OWN-12): the device seat's
/// writer records each recall, as for the MCP server's (RCL-07), and
/// the scope `room` is the personal room alone. SEC-13 sets recall
/// taint only where it is maintained, and ParleyInn maintains none yet;
/// which run such a recall would taint is open (OQ-50 (h)).
/// At a terminal it is the principal's own reading: it records none,
/// and its scope `room` is any room this node holds (VIEW-09).
pub(crate) fn verb_server(
    ctx: &Context,
    home: &Home,
    store: Store,
    node: &Node,
    stderr: &mut dyn Write,
) -> mcp::Server {
    let server = mcp::Server::new(
        store,
        ctx.build.version,
        node.device().public(),
        node.personal_room(),
    );
    if ctx.terminal {
        return server
            .with_labeller(node.device_writer())
            .with_any_held_room();
    }
    let in_force = crate::audit_settings(ctx, home, stderr);
    let redactor = redactor(ctx, &in_force, stderr);

    server.with_recall_writer(recall_writer(node.device_writer(), redactor))
}

/// Audits what the MCP tools came to (RCL-03, RCL-05, RCL-07, SEC-08,
/// PIN-02, LANE-23, OPS-01, I6): a recall cut at its cap, one whose scope
/// extends past its run, one whose recall event went unwritten, one that
/// could not read what it needed, each secret redacted from the arguments
/// it recorded, and a refused pin candidate or join request.
pub(crate) fn audit_notes(ctx: &Context, notes: &[mcp::Note]) {
    for note in notes {
        let occurrence = match note {
            mcp::Note::Truncated(tool) => Occurrence::Degraded {
                kind: Kind::Truncated,
                counter: Counter::RecallTruncated,
                operation: tool,
                detail: "a recall tool stopped at its per-call cap and returned a cursor",
            },
            mcp::Note::Extended { tool, scope } => {
                tracing::info!(tool = *tool, scope = *scope, "recall extended");
                Occurrence::RecallExtended {
                    operation: tool,
                    detail: if *scope == "rooms" {
                        "recall extended past the current run to every room the run has a seat in"
                    } else {
                        "recall extended past the current run to a room the run has a seat in"
                    },
                }
            }
            mcp::Note::NotRecorded(tool) => Occurrence::Degraded {
                kind: Kind::Dropped,
                counter: Counter::RecallNotRecorded,
                operation: tool,
                detail: "a recall was served but its recall event could not be written",
            },
            mcp::Note::ScopeRefused(tool) => refused_recall(
                Kind::Rejected,
                tool,
                "a call was refused: its scope is not one this server serves",
            ),
            mcp::Note::RecordGap(tool) => refused_recall(
                Kind::Failed,
                tool,
                "a call was refused: the record has a gap inside the range asked for",
            ),
            mcp::Note::LabelsFailed { tool, cause } => {
                tracing::warn!(tool = *tool, cause = cause.as_str(), "writer labels failed");
                refused_recall(
                    Kind::Failed,
                    tool,
                    "a call was refused: the writer labels could not be read or assigned",
                )
            }
            mcp::Note::Unread { tool, what, cause } => unread(tool, *what, cause),
            mcp::Note::HitLeftOut { tool, cause } => hit_left_out(tool, cause),
            mcp::Note::JoinsLeftOut { tool, joins } => {
                let Some(left_out) = joins_left_out(tool, joins) else {
                    continue;
                };
                left_out
            }
            mcp::Note::PinCandidateRefused(detail) => refused_pin_candidate(Kind::Rejected, detail),
            mcp::Note::PinCandidateNotRecorded => {
                refused_pin_candidate(Kind::Failed, "a pin candidate could not be recorded")
            }
            mcp::Note::JoinRefused(detail) => refused_join(Kind::Rejected, detail),
            mcp::Note::JoinNotYet => refused_join(
                Kind::TimedOut,
                "the join its principal asked for had not taken effect within 2 s",
            ),
            mcp::Note::JoinUnread(cause) => {
                tracing::warn!(cause = cause.as_str(), "read the record for a join request");
                refused_join(Kind::Failed, "the record could not be read")
            }
            mcp::Note::RedactionLimited => crate::scan_limited_occurrence("mcp"),
            mcp::Note::Redacted(rule) => Occurrence::Keyed {
                kind: Kind::Redacted,
                counter: Counter::Redacted,
                operation: "mcp",
                detail: "redacted from a recall's arguments by rule",
                key: rule,
            },
        };
        let _ = ctx.audit(&occurrence);
    }
}

/// A call of the recall tool `tool` refused for `detail` (RCL-04, I6).
fn refused_recall(kind: Kind, tool: &'static str, detail: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind,
        counter: Counter::RecallRefused,
        operation: tool,
        detail,
    }
}

/// A pin candidate not recorded, for `detail` (PIN-02).
fn refused_pin_candidate(kind: Kind, detail: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind,
        counter: Counter::PinCandidateRefused,
        operation: "pin_candidate_propose",
        detail,
    }
}

/// A run's join request that got no seat, for `detail` (LANE-23).
fn refused_join(kind: Kind, detail: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind,
        counter: Counter::JoinRefused,
        operation: "room_join_request",
        detail,
    }
}

/// Audits what the recall tools came to for a CLI verb. Where its output
/// is not a terminal the verb is a recall tool (OWN-12), and each note is
/// audited. At a terminal it is the principal's own reading, which leaves
/// no entry but for a failure ([`mcp::Note::is_failure`], OPS-01, I6).
pub(crate) fn audit_verb_notes(ctx: &Context, mut notes: Vec<mcp::Note>) {
    if ctx.terminal {
        notes.retain(mcp::Note::is_failure);
    }

    audit_notes(ctx, &notes);
}

/// The occurrence of a call of `tool` refused because `what` could not
/// be read, logged with its cause. The log alone holds the cause,
/// redacted: the answer is fixed text and so is the entry's detail
/// (RCL-04, SEC-08).
fn unread(tool: &'static str, what: mcp::Unread, cause: &str) -> Occurrence<'static> {
    tracing::warn!(tool, cause, "recall read failed");

    let detail = match what {
        mcp::Unread::SearchIndex => "a call was refused: the search index could not be read",
        mcp::Unread::QuarantineSet => "a call was refused: the quarantine set could not be read",
        mcp::Unread::WideningQuarantine(_) => {
            "a call was refused: the selector of a widening quarantine could not be read"
        }
        mcp::Unread::Record | mcp::Unread::RecordAtAddress => {
            "a call was refused: the record could not be read"
        }
        mcp::Unread::LandmarksInTime => {
            let detail = "a call was refused: the landmarks were not read in time";
            return refused_recall(Kind::TimedOut, tool, detail);
        }
    };

    refused_recall(Kind::Failed, tool, detail)
}

/// The occurrence of a search of `tool` served without a hit, logged with
/// why the hit was left out. No recall was refused, so it feeds a counter
/// of its own.
fn hit_left_out(tool: &'static str, cause: &str) -> Occurrence<'static> {
    tracing::warn!(tool, cause, "recall hit left out");

    Occurrence::Degraded {
        kind: Kind::Dropped,
        counter: Counter::RecallHitLeftOut,
        operation: tool,
        detail: "a search left out an event whose trust level or quarantine could not be derived",
    }
}

/// The occurrence of a call of `tool` that passed over `joins`, logged once
/// with their number and the first; none without one. No recall was refused and nothing is missing
/// from the answer, as such a join adds no run a seat (LANE-23, I8).
fn joins_left_out(tool: &'static str, joins: &BTreeSet<NoRunSeat>) -> Option<Occurrence<'static>> {
    let first = joins.first()?;
    tracing::warn!(tool, joins = joins.len(), first = %first, "leave joins out of a recall");

    Some(Occurrence::Counted {
        kind: Kind::Rejected,
        counter: Counter::RecallJoinLeftOut,
        operation: tool,
        count: NonZeroUsize::new(joins.len())?,
        detail: "joins that rest on no ask of this node's principal that covers their run and room, or whose seat this node's device key did not certify as a run seat, so recall leaves those seats out",
    })
}

#[cfg(test)]
mod tests;
