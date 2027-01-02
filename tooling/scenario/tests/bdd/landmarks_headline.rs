//! The steps of LMK-02 to LMK-04: what the landmark of a closed span
//! says, over `landmark_list` and `parinn landmark list`, and what never
//! enters it. Each scenario writes a run whose lines the step knows, so
//! what a landmark holds is compared whole.
//!
//! `@LMK-04` stays pending for its flagged event, which no one can flag
//! before PRV-07 ships (M5).

use std::collections::BTreeMap;

use ::record::digest::Digest;
use ::record::event::{EventKind, Provenance};
use ::record::id::WriterId;
use cucumber::{given, then, when};
use serde_json::{Value, json};

use crate::World;
use crate::erasure::{expect_success, person_runs, purge_run_events};
use crate::live::store;
use crate::recall_scope::{bind_run, call_bound};
use crate::record::last_run;
use crate::record_hooks::{attended_mark, prompt_submit, run_hook, session_start, typed_line};
use crate::record_ingest::own_writer;
use crate::record_search::last_reply;
use crate::record_transcript::ingest;
use crate::security_redaction::{append, transcript};

/// The run LMK-02's steps play. Its harness session has the same name.
const RUN: &str = "two-closed-spans";

/// What the person types at each turn, in letters no landmark, no address
/// and no text ParleyInn ships uses.
const PROMPTS: [&str; 3] = ["Διάβασε", "Γράψε", "Σταμάτα"];

/// The path a hostile file path of allowed characters alone has.
fn long_path(characters: usize) -> String {
    format!("src/{}", "a".repeat(characters - 4))
}

/// A line of `harness_session`, whose own number is `n`.
fn line(harness_session: &str, n: usize, mut fields: Value) -> Value {
    fields["sessionId"] = json!(harness_session);
    fields["uuid"] = json!(format!("00000000-0000-4000-8000-{n:012}"));
    fields["timestamp"] = json!("2026-10-02T10:00:00.000Z");
    fields["version"] = json!("2.1.296");
    fields["cwd"] = json!("/w/app");
    fields
}

/// A call of `tool` with `input`, and its result, an error or not.
fn called(tool: &str, input: &Value, is_error: bool) -> [Value; 2] {
    let call = json!({"type": "assistant", "message": {"role": "assistant", "stop_reason": "tool_use",
        "content": [{"type": "tool_use", "id": "toolu_h1", "name": tool, "input": input}]}});
    let result = json!({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": "toolu_h1", "is_error": is_error, "content": "ok"}]}});

    [call, result]
}

/// The lines of each of the run's turns after its typed line.
fn turns() -> [Vec<Value>; 3] {
    let file = |path: &str| json!({"file_path": path});
    let reply = json!({"type": "assistant", "message": {"role": "assistant", "stop_reason": "end_turn",
        "content": [{"type": "text", "text": "done"}]}});
    let first = [
        called("Bash", &json!({"command": "make"}), true),
        called("Edit", &file("src/a.rs"), false),
        called("Edit", &file("src/a.rs"), false),
    ];
    let second = called("Read", &file("docs/b.md"), false);

    [
        first.concat(),
        [second.to_vec(), vec![reply.clone()]].concat(),
        vec![reply],
    ]
}

#[when(regex = r#"^the agent calls the MCP tool "landmark_list" with no scope$"#)]
fn calls_landmark_list(w: &mut World) -> Result<(), String> {
    // Hook handlers and ingest run below no stand-in harness here, so the
    // typed lines are `user` whatever started the test (PRV-15). Both modes
    // play the same attended run: the mode is all that differs.
    let attended = [attended_mark(true)];
    let start = session_start(w, RUN, "startup")?;
    run_hook(w, "SessionStart", &start, &attended)?;
    let path = transcript(w, RUN)?;
    let mut number = 0;
    for (n, (prompt, rest)) in PROMPTS.iter().zip(turns()).enumerate() {
        let id = prompt_id(n);
        let submit = prompt_submit(w, RUN, &id, prompt)?;
        run_hook(w, "UserPromptSubmit", &submit, &attended)?;
        let typed = typed_line(prompt, &id, "typed", RUN)?;
        for fields in std::iter::once(typed).chain(rest) {
            number += 1;
            append(w, RUN, &line(RUN, number, fields))?;
        }
        ingest(w, &path)?;
    }
    bind_run(w, RUN, &[])?;

    call_bound(w, "landmark_list", json!({})).map(drop)
}

/// The landmarks the last `landmark_list` call answered, and nothing but
/// them.
fn answered(w: &mut World) -> Result<Vec<Value>, String> {
    let reply = last_reply(w)?;
    let envelope: Value =
        serde_json::from_str(&reply.text).map_err(|e| format!("{e}: {}", reply.text))?;
    let only = envelope["structural"].as_object().map(serde_json::Map::len);
    if envelope["items"] != json!([]) || only != Some(1) {
        return Err(format!(
            "the envelope holds more than landmarks: {envelope}"
        ));
    }

    envelope["structural"]["landmarks"]
        .as_array()
        .cloned()
        .ok_or_else(|| format!("the envelope holds no landmarks: {envelope}"))
}

/// The run's log: the seq of each `user` event a prompt's line gave, and every
/// event's seq with its kind, both in order.
struct Log {
    writer: WriterId,
    typed: Vec<u64>,
    kinds: Vec<(u64, &'static str)>,
}

impl Log {
    fn of(w: &World, writer: WriterId) -> Result<Self, String> {
        let log = store(w)?.log(writer).map_err(|e| e.to_string())?;
        let mut read = Self {
            writer,
            typed: Vec::new(),
            kinds: Vec::new(),
        };
        for event in log {
            let header = event.link.header;
            let text = event.content.unwrap_or_default()["text"].to_string();
            let seq = header.address.seq.get();
            read.kinds.push((seq, header.kind.as_str()));
            if header.provenance == Provenance::User && PROMPTS.iter().any(|p| text.contains(p)) {
                read.typed.push(seq);
            }
        }

        Ok(read)
    }

    /// The events of each kind from `from` to `to`.
    fn counts(&self, from: u64, to: u64) -> BTreeMap<&'static str, u64> {
        let mut counts = BTreeMap::new();
        for (_, kind) in self.kinds.iter().filter(|(s, _)| (from..=to).contains(s)) {
            *counts.entry(*kind).or_default() += 1;
        }
        counts
    }
}

#[then(
    regex = r"^there is one landmark per closed span with its address range, turn range, event counts by kind, tool call counts, touched file paths and error indicator$"
)]
fn one_landmark_per_closed_span(w: &mut World) -> Result<(), String> {
    let writer = own_writer(w, RUN)?;
    let log = Log::of(w, writer)?;
    // The first span starts with the log, whatever lies before its turn.
    let [_, second, third] = log.typed.as_slice() else {
        return Err(format!("the record holds typed lines at {:?}", log.typed));
    };
    let store = store(w)?;
    let seat = store.seat(log.writer).map_err(|e| e.to_string())?;
    let room = seat.ok_or("the run has no seat")?.room;
    let of = |turn: u64, from: u64, to: u64, said: Value| {
        let mut wanted = said;
        wanted["address_range"] = json!(format!("parinn:room/{room}/w/{}/{from}-{to}", log.writer));
        wanted["run"] = json!("current");
        wanted["turns"] = json!([turn, turn]);
        wanted["events"] = json!(log.counts(from, to));
        wanted["other_tools"] = json!(0);
        wanted["other_files"] = json!(0);
        wanted["purged"] = json!(0);
        wanted
    };
    let wanted = [
        of(
            2,
            *second,
            *third - 1,
            json!({"tools": {"Read": 1}, "files": ["docs/b.md"], "errors": 0}),
        ),
        of(
            1,
            1,
            *second - 1,
            json!({"tools": {"Edit": 2, "Bash": 1}, "files": ["src/a.rs"], "errors": 1}),
        ),
    ];
    let got = answered(w)?;
    if got == wanted {
        return Ok(());
    }

    Err(format!(
        "landmark_list answered {}, wanting {}",
        json!(got),
        json!(wanted)
    ))
}

/// The prompt id of the run's turn `n`, from 0.
fn prompt_id(n: usize) -> String {
    format!("7761911f-d0d3-455b-a491-45a2837bbf5{n}")
}

/// Fails unless an attended match of each of the run's prompts is
/// recorded, and of no other prompt.
fn matched_attended(w: &World) -> Result<(), String> {
    let store = store(w)?;
    let mut found = Vec::new();
    for writer in store.writers().map_err(|e| e.to_string())? {
        for event in store.log(writer).map_err(|e| e.to_string())? {
            let said = event.content.unwrap_or_default();
            if event.link.header.kind == EventKind::PromptMatch {
                found.push(
                    [&said["prompt_id"], &said["result"], &said["attended"]].map(Value::clone),
                );
            }
        }
    }
    found.sort_by_key(|[id, ..]| id.to_string());
    let wanted: Vec<_> = (0..PROMPTS.len())
        .map(|n| [json!(prompt_id(n)), json!("matched"), json!(true)])
        .collect();
    if found == wanted {
        return Ok(());
    }

    Err(format!(
        "the prompt matches are {found:?}, wanting {wanted:?}"
    ))
}

#[then(
    regex = r#"^no landmark carries any character of a "user" event( matched to the prompt its hook handler got with the attended mark)?$"#
)]
fn no_character_of_the_user(w: &mut World, matched: String) -> Result<(), String> {
    let writer = own_writer(w, RUN)?;
    let log = Log::of(w, writer)?;
    if log.typed.len() != PROMPTS.len() {
        return Err(format!("the record holds typed lines at {:?}", log.typed));
    }
    if !matched.is_empty() {
        matched_attended(w)?;
    }
    let text = last_reply(w)?.text;
    let typed: String = PROMPTS.concat();
    match text.chars().find(|c| typed.contains(*c)) {
        None => Ok(()),
        Some(c) => Err(format!("landmark_list answered {c:?} of a prompt: {text}")),
    }
}

#[then(
    regex = r#"^once the person purges the tool call of a closed span, "landmark_list" says 1 of that span's events was purged and names neither its tool nor its file, and says 0 of each other span$"#
)]
fn says_what_a_purge_erased(w: &mut World) -> Result<(), String> {
    let writer = own_writer(w, RUN)?;
    let log = store(w)?.log(writer).map_err(|e| e.to_string())?;
    let call = log
        .iter()
        .find(|e| {
            e.content
                .as_ref()
                .is_some_and(|c| c.to_string().contains("docs/b.md"))
        })
        .ok_or("no event holds the span's one tool call")?;
    let seq = call.link.header.address.seq.get();
    let before = answered(w)?;
    purge_run_events(w, RUN, seq, seq)?;
    call_bound(w, "landmark_list", json!({}))?;
    let mut wanted = before;
    wanted[0]["purged"] = json!(1);
    wanted[0]["tools"] = json!({});
    wanted[0]["files"] = json!([]);
    let got = answered(w)?;
    if got == wanted {
        return Ok(());
    }

    Err(format!(
        "after the purge landmark_list answered {}, wanting {}",
        json!(got),
        json!(wanted)
    ))
}

/// Fills the transcript `name` with `lines`, and ingests it.
fn record(w: &mut World, name: &str, lines: Vec<Value>) -> Result<(), String> {
    for (n, fields) in lines.into_iter().enumerate() {
        append(w, name, &line(name, n + 1, fields))?;
    }
    let path = transcript(w, name)?;

    ingest(w, &path)
}

/// A typed line.
fn typed() -> Value {
    json!({"type": "user", "promptSource": "sdk", "message": {"role": "user", "content": "go on"}})
}

/// The value a scenario's cell stands for.
fn spelled(value: &str) -> String {
    match value {
        "a 161-character path of allowed chars" => long_path(161),
        value => value.to_owned(),
    }
}

/// What the steps track: the value as the transcript holds it.
#[derive(Debug, Default)]
struct Hostile(String);

#[given(regex = r#"(?s)^the transcript has a (file path|tool name|MCP server name) value "(.+)"$"#)]
fn hostile_value(w: &mut World, field: String, value: String) -> Result<(), String> {
    let value = spelled(&value);
    let (tool, input) = match field.as_str() {
        "file path" => ("Read".to_owned(), json!({"file_path": value})),
        // A server's name reaches a landmark within its tools' names alone.
        "MCP server name" => (format!("{value}__run"), json!({})),
        _ => (value.clone(), json!({})),
    };
    let of_field = if field == "file path" {
        value
    } else {
        tool.clone()
    };
    w.section::<Hostile>().0 = of_field;
    let call = called(&tool, &input, false);
    let lines = [vec![typed()], call.to_vec(), vec![typed()]].concat();

    record(w, "hostile-field-names", lines)
}

/// The landmarks the last `parinn landmark list --json` listed.
fn listed(w: &mut World) -> Result<Vec<Value>, String> {
    expect_success(w, "parinn landmark list")?;
    let list: Value =
        serde_json::from_slice(&last_run(w)?.stdout).map_err(|e| format!("the list: {e}"))?;
    let spans = list["spans"].as_array().ok_or("the list has no spans")?;

    Ok(spans
        .iter()
        .filter(|s| s["closed"] == true)
        .map(|s| s["landmark"].clone())
        .collect())
}

#[then(regex = r#"^the landmark shows that (file path|tool name|MCP server name) as "(.+)"$"#)]
fn shows_the_field(w: &mut World, field: String, shown: String) -> Result<(), String> {
    let value = w.section::<Hostile>().0.clone();
    let hash = Digest::of(&[value.as_bytes()]).to_hex();
    let wanted = shown.replace("HASH8", &hash[..8]);
    let [landmark] = &listed(w)?[..] else {
        return Err("wanting one closed span".to_owned());
    };
    let (got, wanted) = match field.as_str() {
        "file path" => (&landmark["files"], json!([wanted])),
        _ => (&landmark["tools"], json!({wanted: 1})),
    };
    if *got == wanted {
        return Ok(());
    }

    Err(format!("the landmark shows {got}, wanting {wanted}"))
}

/// The run LMK-04's steps play.
const HELD_RUN: &str = "flagged-and-quarantined";

/// The tool and the file the held event names, and no other event does.
const HELD: [&str; 2] = ["mcp__held__tool", "held/secret.rs"];

#[given(
    regex = r#"^its event A1·12, a tool call naming a file, is quarantined by "parinn ([^"]+)"$"#
)]
fn held_event(w: &mut World, command: String) -> Result<(), String> {
    let [tool, file] = HELD;
    let other = called("Read", &json!({"file_path": "src/a.rs"}), false);
    let mut held = called("Write", &json!({"file_path": file}), true)[0].clone();
    if let Some(calls) = held["message"]["content"].as_array_mut() {
        calls.push(json!({"type": "tool_use", "id": "toolu_h2", "name": tool, "input": {}}));
    }
    // Ten lines, the typed one first, and then the event held.
    let mut lines = vec![typed()];
    while lines.len() < 11 {
        lines.extend(other.clone());
    }
    record(w, HELD_RUN, [lines, vec![held, typed()]].concat())?;
    // A recall gives the writer its label.
    crate::record_search::call_tool(w, "event_search", json!({"query": "Write"}))?;
    let content = held_content(w)?;
    if let Some(missing) = HELD.iter().find(|name| !content.contains(**name)) {
        return Err(format!("A1·12 names no {missing}: {content}"));
    }
    person_runs(w, &command)?;

    expect_success(w, &command)
}

/// The content of the event A1·12.
fn held_content(w: &mut World) -> Result<String, String> {
    let writer = own_writer(w, HELD_RUN)?;
    let log = store(w)?.log(writer).map_err(|e| e.to_string())?;
    let event = log.get(11).ok_or("the run holds no twelfth event")?;

    Ok(event.content.clone().unwrap_or_default().to_string())
}

#[then(regex = r"^the event counts include the event A1·12$")]
fn counts_the_held_event(w: &mut World) -> Result<(), String> {
    let landmarks = listed(w)?;
    let counted: u64 = landmarks
        .iter()
        .flat_map(|l| l["events"].as_object().into_iter().flatten())
        .filter_map(|(_, n)| n.as_u64())
        .sum();
    // The run's events but the last, which opens the open span.
    let writer = own_writer(w, HELD_RUN)?;
    let held = store(w)?.log(writer);
    let held = held.map_err(|e| e.to_string())?.len() as u64 - 1;
    if counted == held {
        return Ok(());
    }

    Err(format!("the landmarks count {counted} events of {held}"))
}

#[then(
    regex = r"^no tool name, file path or other text field in any landmark comes from that event$"
)]
fn held_event_names_nothing(w: &mut World) -> Result<(), String> {
    let landmarks = json!(listed(w)?);
    let named = &landmarks[0];
    if named["tools"] != json!({"Read": 5}) || named["files"] != json!(["src/a.rs"]) {
        return Err(format!("the landmark names {named}"));
    }
    let text = landmarks.to_string();
    match HELD.iter().find(|held| text.contains(**held)) {
        None => Ok(()),
        Some(held) => Err(format!("a landmark names {held}: {text}")),
    }
}
