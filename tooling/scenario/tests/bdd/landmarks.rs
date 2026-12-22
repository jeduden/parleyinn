//! The steps of `features/landmarks.feature` (LMK-01): a harness session
//! served by its MCP server, its transcripts from `testdata/spans`, and
//! the spans `parinn landmark list` shows of it. The scenario waits for
//! `parinn run join`, whose step is not bound yet.

use std::collections::BTreeMap;
use std::fs;

use ::record::event::EventKind;
use cucumber::{given, then};
use serde_json::{Value, json};
use store::source::Source;

use crate::World;
use crate::live::{lines_read, source_key, store, wait_until};
use crate::record::{last_run, run_core};
use crate::record_hooks::session_path;
use crate::record_live::{harness, live, serve};

const SUBAGENTS: [&str; 2] = ["afg", "abg"];

/// The session the steps name.
#[derive(Debug, Default)]
struct Landmarks {
    session: String,
}

fn session(w: &mut World) -> String {
    w.section::<Landmarks>().session.clone()
}

/// The fixture transcript `name` of the session.
fn fixture(session: &str, name: &str) -> Result<String, String> {
    let path = testkit::repo_root()
        .join("testdata/spans")
        .join(session)
        .join(name);
    fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))
}

/// The lines of the main run's fixture transcript.
fn main_lines(session: &str) -> Result<Vec<Value>, String> {
    fixture(session, "main.jsonl")?
        .lines()
        .map(|l| serde_json::from_str(l).map_err(|e| e.to_string()))
        .collect()
}

#[given(
    regex = r#"^"([^"]+)" contains an isMeta "user" line and a "user" line of command output$"#
)]
fn meta_and_output(w: &mut World, name: String) -> Result<(), String> {
    let lines = main_lines(&name)?;
    let meta = lines
        .iter()
        .any(|l| l["type"] == "user" && l["isMeta"] == true);
    let output = lines.iter().any(|l| {
        l["message"]["content"]
            .as_str()
            .is_some_and(|c| c.starts_with("<local-command-stdout>"))
    });
    w.section::<Landmarks>().session = name;
    (meta && output)
        .then_some(())
        .ok_or_else(|| "the fixture holds no such lines".to_owned())
}

#[given(
    regex = r#"^a background subagent of "([^"]+)" whose first background-end line comes while a call of its own runs in the background, and its second after that call's completion event$"#
)]
fn background_subagent(w: &mut World, name: String) -> Result<(), String> {
    let ends = |text: &str, call: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|l| {
                l["message"]["content"]
                    .as_str()
                    .is_some_and(|c| c.contains(&format!("<tool-use-id>{call}<")))
            })
            .filter_map(|l| l["timestamp"].as_str().map(str::to_owned))
            .collect()
    };
    let parent = ends(&fixture(&name, "main.jsonl")?, "toolu_bg");
    let own = ends(&fixture(&name, "subagents/agent-abg.jsonl")?, "toolu_bash");
    w.section::<Landmarks>().session = name;
    match (parent.as_slice(), own.as_slice()) {
        ([first, second], [done]) if first < done && done < second => Ok(()),
        _ => Err(format!(
            "the lines are ordered otherwise: {parent:?} {own:?}"
        )),
    }
}

#[given(
    regex = r#"^the run is served by its harness session's MCP server, and its harness session then ends$"#
)]
fn served_then_ended(w: &mut World) -> Result<(), String> {
    let name = session(w);
    serve(w, &name, "startup", &[])?;
    let main = session_path(w, &name)?;
    live(w).transcripts.insert(name.clone(), main.clone());
    let subagents = main.with_extension("").join("subagents");
    fs::create_dir_all(&subagents).map_err(|e| e.to_string())?;
    for agent in SUBAGENTS {
        let file = format!("agent-{agent}.jsonl");
        let text = fixture(&name, &format!("subagents/{file}"))?;
        fs::write(subagents.join(file), text).map_err(|e| e.to_string())?;
    }
    let text = fixture(&name, "main.jsonl")?;
    fs::write(&main, &text).map_err(|e| e.to_string())?;
    wait_until("the main transcript to be read", || {
        Ok(lines_read(w, &main)? == text.lines().count() as u64)
    })?;
    let end = json!({"session_id": name, "transcript_path": main, "cwd": "/w/app",
        "hook_event_name": "SessionEnd", "reason": "other"});
    harness(w)?.hook("SessionEnd", &end)?;
    live(w)
        .harness
        .take()
        .ok_or("no MCP server is running")?
        .stop()
}

/// One span: its run, its writer, the lines it holds, what started it
/// and whether it is closed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    run: String,
    writer: String,
    lines: Vec<u64>,
    start: String,
    closed: bool,
}

/// The transcripts of the session, by their run.
fn transcripts(w: &mut World) -> Result<BTreeMap<String, std::path::PathBuf>, String> {
    let name = session(w);
    let main = session_path(w, &name)?;
    let subagents = main.with_extension("").join("subagents");
    let mut all = BTreeMap::from([(name.clone(), main)]);
    for agent in SUBAGENTS {
        all.insert(
            format!("{name}/{agent}"),
            subagents.join(format!("agent-{agent}.jsonl")),
        );
    }
    Ok(all)
}

/// The line number of each event the record holds of a line, by address.
fn placed(w: &mut World) -> Result<BTreeMap<String, u64>, String> {
    let paths = transcripts(w)?;
    let store = store(w)?;
    let mut lines = BTreeMap::new();
    for path in paths.values() {
        let generations: Vec<Source> = store
            .generations(&source_key(path))
            .map_err(|e| e.to_string())?;
        for generation in generations {
            for placed in store.placed(generation.id).map_err(|e| e.to_string())? {
                lines.insert(placed.address.to_string(), placed.place.line);
            }
        }
    }
    Ok(lines)
}

/// The spans the last command listed.
fn listed(w: &mut World) -> Result<Vec<Value>, String> {
    let out = last_run(w)?;
    let listed: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("{e}: {}", String::from_utf8_lossy(&out.stderr)))?;
    listed["spans"]
        .as_array()
        .cloned()
        .ok_or_else(|| format!("no spans: {listed}"))
}

fn shown(w: &mut World) -> Result<Vec<Shown>, String> {
    let lines = placed(w)?;
    listed(w)?
        .iter()
        .map(|s| {
            let split = |key: &str| {
                s[key]
                    .as_str()
                    .and_then(|a| a.rsplit_once(':'))
                    .and_then(|(w, seq)| Some((w.to_owned(), seq.parse::<u64>().ok()?)))
                    .ok_or_else(|| format!("no address at {key}: {s}"))
            };
            let ((writer, from), (_, to)) = (split("from")?, split("to")?);
            Ok(Shown {
                run: s["run"].as_str().unwrap_or_default().to_owned(),
                lines: (from..=to)
                    .filter_map(|seq| lines.get(&format!("{writer}:{seq}")).copied())
                    .collect(),
                writer,
                start: s["start"].as_str().unwrap_or_default().to_owned(),
                closed: s["closed"] == true,
            })
        })
        .collect()
}

/// The spans of the run `run`.
fn of_run(w: &mut World, run: &str) -> Result<Vec<Shown>, String> {
    Ok(shown(w)?.into_iter().filter(|s| s.run == run).collect())
}

/// The line numbers of the main run's lines `wanted` holds of.
fn main_numbers(w: &mut World, wanted: impl Fn(&Value) -> bool) -> Result<Vec<u64>, String> {
    let lines = main_lines(&session(w))?;
    Ok(lines
        .iter()
        .zip(1..)
        .filter(|(l, _)| wanted(l))
        .map(|(_, n)| n)
        .collect())
}

#[then(
    regex = r#"^a new span starts at each user turn, each compaction, each subagent start and end, and where the run's events move to its seat's writer in "([^"]+)"$"#
)]
fn spans_start(w: &mut World, _room: String) -> Result<(), String> {
    let name = session(w);
    let spans = of_run(w, &name)?;
    let firsts: BTreeMap<u64, &str> = spans
        .iter()
        .filter_map(|s| Some((*s.lines.first()?, s.start.as_str())))
        .collect();
    let turns = main_numbers(w, |l| {
        l["promptSource"] == "sdk" && l["message"]["content"].is_string()
    })?;
    let compactions = main_numbers(w, |l| l["subtype"] == "compact_boundary")?;
    let calls = main_numbers(w, |l| l["message"]["content"][0]["name"] == "Agent")?;
    let reports = main_numbers(w, |l| l["toolUseResult"]["status"] == "completed")?;
    let ends = main_numbers(w, |l| l["promptSource"] == "system")?;
    let last_end = ends.last().copied().into_iter();
    let wanted = turns
        .into_iter()
        .map(|n| (n, "user_turn"))
        .chain(compactions.into_iter().map(|n| (n, "compaction")))
        .chain(calls.into_iter().map(|n| (n, "subagent_start")))
        .chain(
            reports
                .into_iter()
                .chain(last_end)
                .map(|n| (n, "subagent_end")),
        )
        .collect::<BTreeMap<_, _>>();
    if firsts != wanted {
        return Err(format!("spans start at {firsts:?}, want {wanted:?}"));
    }
    // The run keeps one writer until `parinn run join` moves it: the
    // step that binds the join extends this one to the second writer.
    Ok(())
}

/// The causes and reported lines of the run ends the device seat holds.
fn run_ends(w: &mut World) -> Result<Vec<(String, String, Option<u64>)>, String> {
    let lines = placed(w)?;
    let store = store(w)?;
    let mut ends = Vec::new();
    for seat in store.seats().map_err(|e| e.to_string())? {
        store
            .visit_log(
                seat.writer,
                &|kind, _| kind == EventKind::RunEnd,
                &mut |event| {
                    let content = event.content.unwrap_or_default();
                    ends.push((
                        content["cause"].as_str().unwrap_or_default().to_owned(),
                        content["last"].as_str().unwrap_or_default().to_owned(),
                        content["report"]
                            .as_str()
                            .and_then(|r| lines.get(r).copied()),
                    ));
                },
            )
            .map_err(|e| e.to_string())?;
    }
    Ok(ends)
}

/// Whether the last span of `run` is closed, and its run end's cause and
/// reported line.
fn closed_by(w: &mut World, run: &str) -> Result<(String, Option<u64>), String> {
    let spans = of_run(w, run)?;
    let last = spans.last().ok_or_else(|| format!("no span of {run}"))?;
    if !last.closed {
        return Err(format!("the last span of {run} is open"));
    }
    let listed = listed(w)?;
    let to = listed
        .iter()
        .filter(|s| s["run"] == run)
        .filter_map(|s| s["to"].as_str())
        .next_back()
        .ok_or("no span")?
        .to_owned();
    run_ends(w)?
        .into_iter()
        .find(|(_, at, _)| *at == to)
        .map(|(cause, _, report)| (cause, report))
        .ok_or_else(|| format!("no run end names {to}"))
}

#[then(
    regex = r#"^the foreground subagent's last span closes at its subagent end, where its report reaches the parent's transcript, and the run's last span where its harness session ends, each recorded by the MCP server as a structural event$"#
)]
fn foreground_and_main_close(w: &mut World) -> Result<(), String> {
    let name = session(w);
    let report = main_numbers(w, |l| l["toolUseResult"]["status"] == "completed")?;
    let foreground = closed_by(w, &format!("{name}/afg"))?;
    let main = closed_by(w, &name)?;
    if foreground != ("subagent_result".to_owned(), report.first().copied()) {
        return Err(format!("the foreground run ended by {foreground:?}"));
    }
    if main != ("harness_session_end".to_owned(), None) {
        return Err(format!("the main run ended by {main:?}"));
    }
    Ok(())
}

#[then(
    regex = r#"^the background subagent's last span closes at the completion event of its second background-end line, not at its first, which is interim$"#
)]
fn background_closes(w: &mut World) -> Result<(), String> {
    let name = session(w);
    let ends = main_numbers(w, |l| l["promptSource"] == "system")?;
    let got = closed_by(w, &format!("{name}/abg"))?;
    if got != ("background_end".to_owned(), ends.get(1).copied()) {
        return Err(format!(
            "the background run ended by {got:?}, lines {ends:?}"
        ));
    }
    Ok(())
}

#[then(regex = r#"^no span contains events of two writers$"#)]
fn one_writer_each(w: &mut World) -> Result<(), String> {
    for span in listed(w)? {
        let writer = |key: &str| span[key].as_str().and_then(|a| a.rsplit_once(':'));
        if writer("from").map(|a| a.0) != writer("to").map(|a| a.0) {
            return Err(format!("a span of two writers: {span}"));
        }
    }
    Ok(())
}

#[then(regex = r#"^neither the isMeta line nor the command output starts a span$"#)]
fn neither_starts(w: &mut World) -> Result<(), String> {
    let name = session(w);
    let others = main_numbers(w, |l| {
        l["isMeta"] == true
            || l["message"]["content"]
                .as_str()
                .is_some_and(|c| c.starts_with("<local-command-stdout>"))
    })?;
    let spans = of_run(w, &name)?;
    match spans
        .iter()
        .find(|s| s.lines.first().is_some_and(|n| others.contains(n)))
    {
        Some(span) => Err(format!("a span starts at such a line: {span:?}")),
        None => Ok(()),
    }
}

#[then(regex = r#"^after the person runs "parinn rebuild" the span boundaries are identical$"#)]
fn identical_after_rebuild(w: &mut World) -> Result<(), String> {
    let before = listed(w)?;
    run_core(w, &["rebuild"], None)?;
    run_core(w, &["landmark", "list", "--json"], None)?;
    let after = listed(w)?;
    (before == after)
        .then_some(())
        .ok_or_else(|| format!("{before:?} became {after:?}"))
}
