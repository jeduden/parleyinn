//! What REC-29 reads of the record beside each run's tool calls: the
//! run each writer's lines name by their harness session and agent id,
//! the parent link an `Agent` tool result's agent id gives a subagent's
//! run (REC-02), and each harness session's start and end observations
//! and each completion event (REC-28).
//!
//! It fails closed. A writer whose lines name no run, or two, is a run
//! of its own that no harness session holds and no parent link names,
//! so it orders nothing. A subagent's run whose agent id no `Agent` tool
//! result of its harness session claims, or two claim, or that two
//! writers' lines name, has a parent link naming no tool call. A tool
//! result naming an agent id by `resumedAgentId` or `revivedAgentId`, in
//! any harness session, claims it again: the subagent's run with that
//! agent id has a parent link naming no tool call and counts as holding
//! a call run in the background. It reads only what it is given, from
//! the writer logs: no clock, no disk (I10).

use std::collections::{BTreeMap, BTreeSet};

use record::event::EventKind;
use record::id::{Address, Seq, WriterId};
use serde_json::Value;
use store::WorktreeDigest;

use super::between::{Parent, Record, Run, RunId, Session};
use super::check_events::CallInterval;

/// What each writer's tool call and tool result lines say of its run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lines {
    /// The run each writer's lines name, for each writer whose lines
    /// name one.
    pub(crate) named: BTreeMap<WriterId, RunId>,
    /// The agent ids each writer's `Agent` tool results claim, each with
    /// its call's tool-use id.
    pub(crate) claims: BTreeMap<WriterId, Vec<(String, String)>>,
    /// The agent ids any writer's tool results name by `resumedAgentId`
    /// or `revivedAgentId`: subagents' runs the harness continued.
    pub(crate) continued: BTreeSet<String>,
    /// Why each line that does not read was left out (I6).
    pub(crate) unread: Vec<&'static str>,
}

impl Lines {
    /// Each subagent's run, by its harness session and agent id, with
    /// the writers whose lines name it and the `Agent` calls whose tool
    /// results claim it, indexed once (NFR-05).
    pub(crate) fn agents(&self) -> Agents<'_> {
        let mut agents = Agents {
            continued: self.continued.iter().map(String::as_str).collect(),
            ..Agents::default()
        };
        for (writer, (session, agent)) in &self.named {
            if let Some(agent) = agent {
                agents
                    .writers
                    .entry((session.as_str(), agent.as_str()))
                    .or_default()
                    .push(*writer);
            }
        }
        for (writer, claims) in &self.claims {
            let Some((session, _)) = self.named.get(writer) else {
                continue;
            };
            for (agent, call) in claims {
                agents
                    .claims
                    .entry((session.as_str(), agent.as_str()))
                    .or_default()
                    .push((*writer, call.as_str()));
            }
        }

        agents
    }
}

/// [`Lines`] indexed by subagent run, in ordered maps (I10).
#[derive(Debug, Default)]
pub(crate) struct Agents<'l> {
    writers: BTreeMap<(&'l str, &'l str), Vec<WriterId>>,
    claims: BTreeMap<(&'l str, &'l str), Vec<(WriterId, &'l str)>>,
    continued: BTreeSet<&'l str>,
}

impl Agents<'_> {
    /// The writer whose lines name the subagent's run of `session` with
    /// the agent id `agent`, when exactly one writer's do.
    pub(crate) fn writer_of(&self, session: &str, agent: &str) -> Option<WriterId> {
        match self.writers.get(&(session, agent)).map(Vec::as_slice) {
            Some([writer]) => Some(*writer),
            _ => None,
        }
    }

    /// Whether the run `id` is a subagent's whose agent id a tool result
    /// names by `resumedAgentId` or `revivedAgentId`.
    fn continued(&self, id: &RunId) -> bool {
        id.1.as_deref()
            .is_some_and(|agent| self.continued.contains(agent))
    }

    /// The parent link of the run `id`: none for a main run; for a
    /// subagent's that one writer's lines name and no tool result
    /// continues, the one `Agent` call of a run of its harness session
    /// whose tool result claims its agent id; else one naming no tool
    /// call (REC-02).
    fn parent(&self, id: &RunId) -> Parent {
        let (session, Some(agent)) = id else {
            return Parent::None;
        };
        if self.writer_of(session, agent).is_none() || self.continued(id) {
            return Parent::NamesNothing;
        }
        match self
            .claims
            .get(&(session.as_str(), agent.as_str()))
            .map(Vec::as_slice)
        {
            Some([(writer, call)]) => Parent::Names {
                writer: *writer,
                call: (*call).to_owned(),
            },
            _ => Parent::NamesNothing,
        }
    }
}

/// What the structural events of the seats read record of harness
/// sessions and of calls run in the background.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Observed {
    /// Each harness session's start and end observations.
    pub(crate) sessions: BTreeMap<String, Session>,
    /// Each call a completion event ends, by the writer whose log holds
    /// its background-end line and its tool-use id, at that line's seq,
    /// the latest when two do.
    pub(crate) completions: BTreeMap<(WriterId, String), Seq>,
    /// Why each start or end observation or completion event that does
    /// not read was left out (I6).
    pub(crate) unread: Vec<&'static str>,
}

impl Observed {
    /// Adds what the structural event of `kind` with `content` records,
    /// when it is a start or end observation or a completion event.
    pub(crate) fn add(&mut self, kind: EventKind, content: &Value) {
        match kind {
            EventKind::HookObservation => self.observation(content),
            EventKind::CompletionEvent => self.completion(content),
            _ => {}
        }
    }

    /// A start observation keeps its hook order and worktree digest, an
    /// end observation its hook order; a field that does not read is
    /// none, so it orders nothing, and a hook order that does not read is
    /// counted as unread (I6).
    fn observation(&mut self, content: &Value) {
        let text = |key| content.get(key).and_then(Value::as_str);
        let hook = text("hook");
        if !matches!(hook, Some("SessionStart" | "SessionEnd")) {
            return;
        }
        let Some(session) = text("harness_session").filter(|s| !s.is_empty()) else {
            self.unread
                .push("a start or end observation names no harness session");
            return;
        };
        let order = match content.get("hook_order") {
            None | Some(Value::Null) => None,
            Some(order) => {
                let order = order.as_u64();
                if order.is_none() {
                    self.unread
                        .push("a start or end observation's hook order does not read");
                }
                order
            }
        };
        if hook == Some("SessionEnd") {
            let observed = self.sessions.entry(session.to_owned()).or_default();
            observed.ends.push(order);
            return;
        }
        let digest = text("worktree_digest")
            .zip(text("digest_key"))
            .map(|(digest, key)| WorktreeDigest {
                digest: digest.to_owned(),
                key: key.to_owned(),
            });
        let field = |key| content.get(key).is_some_and(|v| !v.is_null());
        if digest.is_none() && (field("worktree_digest") || field("digest_key")) {
            self.unread
                .push("a start observation's worktree digest does not read");
        }
        let observed = self.sessions.entry(session.to_owned()).or_default();
        observed.starts.push((order, digest));
    }

    /// A completion event names its background-end line, by an address
    /// with no room, and the tool-use id of the call it ends.
    fn completion(&mut self, content: &Value) {
        let text = |key| content.get(key).and_then(Value::as_str);
        let event = text("event")
            .and_then(|e| Address::parse(e).ok())
            .and_then(|(address, room)| room.is_none().then_some(address));
        let (Some(event), Some(id)) = (event, text("tool_use_id").filter(|id| !id.is_empty()))
        else {
            self.unread
                .push("a completion event names no background-end line or tool call");
            return;
        };
        let at = self
            .completions
            .entry((event.writer, id.to_owned()))
            .or_insert(event.seq);
        *at = (*at).max(event.seq);
    }
}

/// What REC-29 reads: each writer's tool calls `calls` under the run its
/// `lines` name, with its parent link, beside what was `observed`.
pub(crate) fn record(
    calls: &BTreeMap<WriterId, Vec<CallInterval>>,
    lines: &Lines,
    observed: Observed,
) -> Record {
    let agents = lines.agents();
    let mut runs: BTreeMap<RunId, Run> = BTreeMap::new();
    for (writer, held) in calls {
        let (id, parent) = match lines.named.get(writer) {
            Some(id) => (id.clone(), agents.parent(id)),
            None => (unnamed(*writer), Parent::NamesNothing),
        };
        let continued = agents.continued(&id);
        let run = runs.entry(id).or_default();
        run.parent = parent;
        run.continued = continued;
        run.calls.insert(*writer, held.clone());
    }

    Record {
        runs,
        sessions: observed.sessions,
        completions: observed.completions,
    }
}

/// The run of its own a writer whose lines name none stands for: no
/// harness session's, as no harness session is empty.
fn unnamed(writer: WriterId) -> RunId {
    (String::new(), Some(writer.to_string()))
}

#[cfg(test)]
mod tests;
