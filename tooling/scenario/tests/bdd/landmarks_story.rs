//! What LMK-01's harness session writes, and when. Each `Given` of the
//! scenario adds to a [`Story`] the lines its clause speaks of, each
//! with a label the later steps know it by. [`play`] then plays the story
//! under the harness session's MCP servers: it appends a batch of lines, waits until
//! the server has read them, and goes on.
//!
//! A batch is one write, so the server never reads part of one: lines
//! that would end a run but for the next one share a batch.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use ::record::commitment::CommitmentKey;
use ::record::event::{EventKind, Provenance};
use administration::node::Node;
use serde_json::{Value, json};
use store::NewEvent;

use crate::World;
use crate::landmarks::{Landmarks, run_ends};
use crate::landmarks_session::ANOTHER;
use crate::live::{lines_read, source_key, store, wait_until};
use crate::record::first_start;
use crate::record_hooks::{counted, session_path};
use crate::record_live::{harness, live, serve};

/// The agent id of a subagent; none for the main run.
pub type Agent = Option<&'static str>;

/// The main run.
pub const MAIN: Agent = None;

/// The replies of a run that show two looks for another run's end, as
/// recording one needs. A pass reads the transcripts, then looks, so the
/// pass that reads the first reply looks a second time at what came before
/// it, and that look is over once a pass reads the second. They are never
/// of the run looked at, whose last event they would move.
const LOOKED: [&str; 2] = ["goes on", "goes on again"];

/// What happens next in the harness session.
#[derive(Debug, Clone)]
enum Beat {
    /// The harness appends these lines to the agent's transcript at once.
    Write(Agent, Vec<Value>),
    /// The harness writes the agent's transcript anew.
    Rewrite(Agent, Vec<Value>),
    /// The MCP server records the run end the line of this label calls
    /// for.
    Ends(&'static str),
    /// The harness session is resumed under another MCP server.
    Resume,
}

/// The harness session's lines so far, in the order they are written.
#[derive(Debug, Default)]
pub struct Story {
    /// The harness session's id.
    pub harness_session: String,
    /// Whether the store refuses the first run end, and holds one that
    /// does not read once it is resumed.
    pub refuses_first: bool,
    beats: Vec<Beat>,
    /// Each line's agent and label, by its `uuid`.
    lines: BTreeMap<String, (Agent, &'static str)>,
}

/// How a line says what it is, beside what every line says.
pub type Fields = Value;

/// A line of typed input.
pub fn typed(text: &str) -> Fields {
    json!({"type": "user", "promptSource": "sdk", "message": {"role": "user", "content": text}})
}

/// A reply that ends its turn.
pub fn reply() -> Fields {
    json!({"type": "assistant", "message": {"role": "assistant",
        "content": [{"type": "text", "text": "done"}], "stop_reason": "end_turn"}})
}

/// A call of `tool`, whose tool-use id is `call`.
pub fn calls(tool: &str, call: &str) -> Fields {
    json!({"type": "assistant", "message": {"role": "assistant",
        "content": [{"type": "tool_use", "id": call, "name": tool, "input": {}}],
        "stop_reason": "tool_use"}})
}

/// The result of `call`, of which the harness says `result`.
pub fn answers(call: &str, result: &Value) -> Fields {
    json!({"type": "user", "toolUseResult": result, "message": {"role": "user",
        "content": [{"type": "tool_result", "tool_use_id": call, "content": "ok"}]}})
}

/// The report of `agent`, run in the foreground by `call`.
pub fn reports(call: &str, agent: &str) -> Fields {
    answers(call, &json!({"status": "completed", "agentId": agent}))
}

/// The result of `call`, which started `agent` in the background.
pub fn starts(call: &str, agent: &str) -> Fields {
    answers(
        call,
        &json!({"status": "async_launched", "isAsync": true, "agentId": agent}),
    )
}

/// The result of `call`, which continued `agent`.
pub fn continues(call: &str, agent: &str) -> Fields {
    answers(call, &json!({"resumedAgentId": agent}))
}

/// The result of `call`, a command run in the background.
pub fn in_background(call: &str) -> Fields {
    answers(call, &json!({"backgroundTaskId": "b1"}))
}

/// The background-end line naming `call`.
pub fn ends(call: &str) -> Fields {
    let text =
        format!("<task-notification>\n<task-id>t</task-id>\n<tool-use-id>{call}</tool-use-id>\n");
    json!({"type": "user", "promptSource": "system", "origin": {"kind": "task-notification"},
        "message": {"role": "user", "content": text}})
}

/// A subagent's delegated task, which its transcript begins with.
pub fn task() -> Fields {
    json!({"type": "user", "parentUuid": null, "message": {"role": "user", "content": "a task"}})
}

/// The message that continues a subagent, as its transcript holds it.
pub fn message() -> Fields {
    json!({"type": "user", "origin": {"kind": "coordinator"},
        "message": {"role": "user", "content": "go on"}})
}

impl Story {
    /// The line of `agent` that `fields` describe, labelled `label`. Each
    /// line's timestamp is a second before that of the line built before.
    pub fn line(&mut self, agent: Agent, label: &'static str, fields: Fields) -> Value {
        let n = self.lines.len() + 1;
        let (minute, second) = (59 - n / 60, 59 - n % 60);
        let mut line = fields;
        let uuid = format!("00000000-0000-4000-8000-{n:012}");
        line["sessionId"] = json!(self.harness_session);
        line["uuid"] = json!(uuid);
        line["timestamp"] = json!(format!("2026-10-02T10:{minute:02}:{second:02}.000Z"));
        line["version"] = json!("2.1.296");
        line["cwd"] = json!("/w/app");
        if let Some(agent) = agent {
            line["agentId"] = json!(agent);
            line["isSidechain"] = json!(true);
        }
        self.lines.insert(uuid, (agent, label));
        line
    }

    fn built(&mut self, agent: Agent, lines: Vec<(&'static str, Fields)>) -> Vec<Value> {
        lines
            .into_iter()
            .map(|(label, fields)| self.line(agent, label, fields))
            .collect()
    }

    /// The harness appends `lines` to the transcript of `agent`.
    pub fn write(&mut self, agent: Agent, lines: Vec<(&'static str, Fields)>) {
        let lines = self.built(agent, lines);
        self.beats.push(Beat::Write(agent, lines));
    }

    /// The harness writes the transcript of `agent` anew: the first
    /// `kept` lines of its last batch, then `lines`.
    pub fn rewrite(&mut self, agent: Agent, kept: usize, lines: Vec<(&'static str, Fields)>) {
        let before = self.beats.iter().rev().find_map(|beat| match beat {
            Beat::Write(of, lines) if *of == agent => Some(lines[..kept].to_vec()),
            _ => None,
        });
        let mut all = before.unwrap_or_default();
        all.extend(self.built(agent, lines));
        self.beats.push(Beat::Rewrite(agent, all));
    }

    /// The MCP server records the run end that the line `label` calls
    /// for, before anything else is written.
    pub fn ended_by(&mut self, label: &'static str) {
        self.beats.push(Beat::Ends(label));
    }

    /// The main run goes on, its lines read one by one, until the MCP
    /// server has looked often enough to record a subagent's run end that
    /// the lines so far wrongly call for.
    pub fn looked_at(&mut self) {
        for label in LOOKED {
            self.write(MAIN, vec![(label, reply())]);
        }
    }

    /// The harness session goes on under another MCP server.
    pub fn resumed(&mut self) {
        self.beats.push(Beat::Resume);
    }

    /// The agent and label of the line whose `uuid` is `uuid`.
    pub fn labelled(&self, uuid: &str) -> Option<(Agent, &'static str)> {
        self.lines.get(uuid).copied()
    }

    /// The timestamp of each line written, in order.
    pub fn timestamps(&self) -> Vec<String> {
        let lines = self.beats.iter().flat_map(|beat| match beat {
            Beat::Write(_, lines) => lines.as_slice(),
            _ => &[],
        });
        lines
            .filter_map(|l| l["timestamp"].as_str().map(str::to_owned))
            .collect()
    }
}

/// The transcript of `agent`'s run, its directory made.
pub fn transcript(w: &mut World, agent: Agent) -> Result<PathBuf, String> {
    let harness_session = w.section::<Landmarks>().story.harness_session.clone();
    let main = session_path(w, &harness_session)?;
    let Some(agent) = agent else {
        return Ok(main);
    };
    let subagents = main.with_extension("").join("subagents");
    fs::create_dir_all(&subagents).map_err(|e| e.to_string())?;
    Ok(subagents.join(format!("agent-{agent}.jsonl")))
}

/// Appends `bytes` to the transcript of `agent` in one write.
pub fn append(w: &mut World, agent: Agent, bytes: &[u8]) -> Result<(), String> {
    let path = transcript(w, agent)?;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())
}

/// Each of `lines` with its line break.
pub fn text(lines: &[Value]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// Waits until the MCP server has read the transcript of `agent` to its
/// end, in its `generation`th transcript generation.
pub fn read_to_end(w: &mut World, agent: Agent, generation: usize) -> Result<(), String> {
    let path = transcript(w, agent)?;
    let held = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let held = held.lines().count() as u64;
    wait_until(&format!("the lines of {agent:?} to be read"), || {
        let store = store(w)?;
        let generations = store
            .generations(&source_key(&path))
            .map_err(|e| e.to_string())?;
        Ok(generations.len() == generation && lines_read(w, &path)? == held)
    })
}

/// A trigger with which the store refuses every run end.
const REFUSE: &str = "CREATE TRIGGER refuse_run_ends BEFORE INSERT ON events \
                      WHEN NEW.kind = 'run_end' BEGIN SELECT RAISE(ABORT, 'refused'); END;";

/// A connection to the scenario's store beside the core's.
pub fn connection(w: &World) -> Result<rusqlite::Connection, String> {
    let path = crate::record::home(w)?.store();
    rusqlite::Connection::open(path).map_err(|e| e.to_string())
}

/// Appends a run end to the device seat that names an event of the main
/// run but no cause, so that it does not read.
fn hold_unread_end(w: &mut World) -> Result<(), String> {
    let home = first_start(w)?;
    let mut store = store(w)?;
    let node = Node::find(&home, &store).map_err(|e| e.to_string())?;
    let harness_session = w.section::<Landmarks>().story.harness_session.clone();
    let runs = store.runs_of(&harness_session).map_err(|e| e.to_string())?;
    let run = runs.first().ok_or("no run is recorded")?;
    let unread = NewEvent {
        kind: EventKind::RunEnd,
        provenance: Provenance::Structural,
        content: json!({"last": format!("{}:1", run.writer)}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    store
        .append(node.device_writer(), &[unread])
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Plays the story under the harness session's MCP servers, then ends the harness
/// session. A store that refuses the first run end does so until the first
/// of them stops.
pub fn play(w: &mut World) -> Result<(), String> {
    first_start(w)?;
    let mut refusing = w.section::<Landmarks>().story.refuses_first;
    if refusing {
        connection(w)?
            .execute_batch(REFUSE)
            .map_err(|e| e.to_string())?;
    }
    let harness_session = w.section::<Landmarks>().story.harness_session.clone();
    append(w, MAIN, b"")?;
    serve(w, &harness_session, "startup", &[])?;
    for beat in w.section::<Landmarks>().story.beats.clone() {
        match beat {
            Beat::Write(agent, lines) => {
                append(w, agent, text(&lines).as_bytes())?;
                read_to_end(w, agent, 1)?;
            }
            Beat::Rewrite(agent, lines) => {
                let path = transcript(w, agent)?;
                let staged = path.with_extension("staged");
                fs::write(&staged, text(&lines)).map_err(|e| e.to_string())?;
                fs::rename(&staged, &path).map_err(|e| e.to_string())?;
                read_to_end(w, agent, 2)?;
            }
            Beat::Ends(_) if refusing => {
                wait_until("the store to refuse a run end", || {
                    Ok(counted(w, "live_ingest_failed")? > 0)
                })?;
            }
            Beat::Ends(label) => recorded(w, label)?,
            Beat::Resume => {
                let refused = std::mem::take(&mut refusing);
                if refused {
                    connection(w)?
                        .execute_batch("DROP TRIGGER refuse_run_ends")
                        .map_err(|e| e.to_string())?;
                }
                stop(w)?;
                if refused {
                    hold_unread_end(w)?;
                }
                serve(w, &harness_session, "resume", &[])?;
            }
        }
    }
    end(w)
}

/// Waits until the record holds the run end the line `label` calls for.
fn recorded(w: &mut World, label: &str) -> Result<(), String> {
    for _ in 0..600 {
        if run_ends(w)?.iter().any(|e| e.ended_by == Some(label)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!(
        "no run end names the line {label:?}: {:?}",
        run_ends(w)?
    ))
}

/// Stops the harness and its MCP server with no end observation.
pub fn stop(w: &mut World) -> Result<(), String> {
    let harness = live(w).harness.take().ok_or("no MCP server is running")?;
    harness.stop()
}

/// Runs the `SessionEnd` hook of the harness session.
pub fn observe_end(w: &mut World) -> Result<(), String> {
    let harness_session = w.section::<Landmarks>().story.harness_session.clone();
    let main = transcript(w, MAIN)?;
    let input = json!({"session_id": harness_session, "transcript_path": main, "cwd": "/w/app",
        "hook_event_name": "SessionEnd", "reason": "other"});
    harness(w)?.hook("SessionEnd", &input)
}

/// Ends the harness session: its `SessionEnd` hook runs, then its MCP
/// server stops.
pub fn end(w: &mut World) -> Result<(), String> {
    observe_end(w)?;
    stop(w)
}

/// Resumes the harness session under another MCP server, which reads the
/// line of typed input `label` that the harness then writes, and looks for
/// the main run's end after it, while another run goes on.
pub fn resume(w: &mut World, label: &'static str) -> Result<(), String> {
    let harness_session = w.section::<Landmarks>().story.harness_session.clone();
    serve(w, &harness_session, "resume", &[])?;
    type_in(w, label)?;
    read_to_end(w, MAIN, 1)?;
    for label in LOOKED {
        say(w, ANOTHER, label, reply())?;
        read_to_end(w, ANOTHER, 1)?;
    }
    Ok(())
}

/// The harness writes the line of typed input `label`.
pub fn type_in(w: &mut World, label: &'static str) -> Result<(), String> {
    say(w, MAIN, label, typed(label))
}

/// The harness writes the line of `agent` that `fields` describe,
/// labelled `label`.
fn say(w: &mut World, agent: Agent, label: &'static str, fields: Fields) -> Result<(), String> {
    let line = w.section::<Landmarks>().story.line(agent, label, fields);
    append(w, agent, text(&[line]).as_bytes())
}
