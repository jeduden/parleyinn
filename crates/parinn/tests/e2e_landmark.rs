//! `parinn landmark list` end to end (LMK-01): a harness session served
//! by its MCP server, its transcripts holding user turns, a compaction,
//! a subagent run in the foreground and one in the background with an
//! interim background-end line, and the foreground one continued, with
//! an interim line of its own. It guards what `@LMK-01` asks while
//! that scenario waits for `parinn run join`.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use record::event::{EventKind, Provenance};
use serde_json::{Value, json};
use store::Store;
use testkit::boundary::{Component, Confinement};
use testkit::harness::{Harness, wait_until};

const HARNESS_SESSION: &str = "turns-compaction-subagent";

fn core() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_parinn"))
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/spans")
        .join(HARNESS_SESSION)
        .join(name);
    fs::read_to_string(path).unwrap()
}

#[track_caller]
fn parinn(home: &Path, args: &[&str]) -> String {
    let out = Confinement::of(Component::Core)
        .unwrap()
        .run(core(), args, home)
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    String::from_utf8(out.stdout).unwrap()
}

fn open(home: &Path) -> Option<Store> {
    let store = home.join(".parinn/store.db");
    store.exists().then(|| Store::open(&store).ok()).flatten()
}

/// How many lines of `transcript` the record holds.
fn lines_read(home: &Path, transcript: &Path) -> u64 {
    let path = fs::canonicalize(transcript).unwrap();
    open(home)
        .and_then(|s| s.source(&path.to_string_lossy()).ok().flatten())
        .map_or(0, |s| s.position.lines)
}

/// Serves the fixture harness session in `home` and ends it; the main
/// transcript's path.
fn served_and_ended(home: &Path) -> PathBuf {
    let projects = home.join(".claude/projects/-w-app");
    let subagents = projects.join(HARNESS_SESSION).join("subagents");
    fs::create_dir_all(&subagents).unwrap();
    let main = projects.join(format!("{HARNESS_SESSION}.jsonl"));
    fs::write(&main, "").unwrap();
    let hook = |event: &str, extra: (&str, &str)| {
        let mut input = json!({"session_id": HARNESS_SESSION, "transcript_path": main,
            "cwd": "/w/app", "hook_event_name": event});
        input[extra.0] = json!(extra.1);
        input
    };

    let mut harness = Harness::start(home, core(), true, &[]).unwrap();
    harness
        .hook("SessionStart", &hook("SessionStart", ("source", "startup")))
        .unwrap();
    // The continuation is written once the runs before it have ended, so
    // the server reads the foreground subagent's report on its own.
    let afg = subagents.join("agent-afg.jsonl");
    let (main_first, main_then) = split(&fixture("main.jsonl"), 18);
    let (afg_first, afg_then) = split(&fixture("subagents/agent-afg.jsonl"), 2);
    let (main_interim, main_last) = split(&main_then, 4);
    let (afg_running, afg_done) = split(&afg_then, 3);
    fs::write(&afg, &afg_first).unwrap();
    fs::write(
        subagents.join("agent-abg.jsonl"),
        fixture("subagents/agent-abg.jsonl"),
    )
    .unwrap();
    fs::write(&main, &main_first).unwrap();
    let ended = |count: usize| {
        wait_until("the run ends to be recorded", || {
            Ok(open(home).is_some() && causes(home).len() == count)
        })
        .unwrap();
    };
    ended(2);
    // The interim line, read while the continued run's call still runs.
    fs::write(&afg, afg_first.clone() + &afg_running).unwrap();
    fs::write(&main, main_first.clone() + &main_interim).unwrap();
    wait_until("the interim line to be read", || {
        Ok(lines_read(home, &main) == 22)
    })
    .unwrap();
    fs::write(&afg, afg_first + &afg_running + &afg_done).unwrap();
    fs::write(&main, main_first + &main_interim + &main_last).unwrap();
    ended(3);
    harness
        .hook("SessionEnd", &hook("SessionEnd", ("reason", "other")))
        .unwrap();
    harness.stop().unwrap();

    main
}

/// `text` after its first `lines` lines, and those lines.
fn split(text: &str, lines: usize) -> (String, String) {
    let mut all = text.split_inclusive('\n');
    let first = all.by_ref().take(lines).collect();

    (first, all.collect())
}

/// Each span as its run, the first and last line it holds, what started
/// it and whether it is closed.
fn spans(home: &Path) -> Vec<(String, u64, u64, String, bool)> {
    let listed: Value =
        serde_json::from_str(&parinn(home, &["landmark", "list", "--json"])).unwrap();
    let store = open(home).unwrap();
    let mut lines: BTreeMap<String, u64> = BTreeMap::new();
    for path in store_sources(home) {
        for generation in store.generations(&path).unwrap() {
            for placed in store.placed(generation.id).unwrap() {
                lines.insert(placed.address.to_string(), placed.place.line);
            }
        }
    }

    listed["spans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let (writer, from) = s["from"].as_str().unwrap().rsplit_once(':').unwrap();
            let to = s["to"].as_str().unwrap().rsplit_once(':').unwrap().1;
            let held: Vec<u64> = (from.parse().unwrap()..=to.parse().unwrap())
                .filter_map(|seq: u64| lines.get(&format!("{writer}:{seq}")).copied())
                .collect();
            (
                s["run"].as_str().unwrap().to_owned(),
                held[0],
                held[held.len() - 1],
                s["start"].as_str().unwrap().to_owned(),
                s["closed"].as_bool().unwrap(),
            )
        })
        .collect()
}

fn store_sources(home: &Path) -> Vec<String> {
    let projects = fs::canonicalize(home.join(".claude/projects/-w-app")).unwrap();
    let subagents = projects.join(HARNESS_SESSION).join("subagents");
    [
        projects.join(format!("{HARNESS_SESSION}.jsonl")),
        subagents.join("agent-afg.jsonl"),
        subagents.join("agent-abg.jsonl"),
    ]
    .iter()
    .map(|p| p.to_string_lossy().into_owned())
    .collect()
}

/// What starts a span at a typed line of the served session. The record
/// calls such a line the user's unless the harness session is nested, as
/// this test's is when a harness runs it (PRV-15).
fn typed_start(home: &Path) -> &'static str {
    let store = open(home).unwrap();
    let mut user = false;
    for seat in store.seats().unwrap() {
        store
            .visit_log(
                seat.writer,
                &|_, provenance| *provenance == Provenance::User,
                &mut |_| user = true,
            )
            .unwrap();
    }

    if user { "user_turn" } else { "tool_turn" }
}

/// The causes of the run ends the record holds.
fn causes(home: &Path) -> Vec<String> {
    let store = open(home).unwrap();
    let mut causes = Vec::new();
    for seat in store.seats().unwrap() {
        store
            .visit_log(
                seat.writer,
                &|kind, _| kind == EventKind::RunEnd,
                &mut |e| causes.push(e.content.unwrap()["cause"].as_str().unwrap().to_owned()),
            )
            .unwrap();
    }
    causes.sort();
    causes
}

#[test]
fn a_served_harness_session_is_split_into_spans_and_each_run_s_end_closes_its_last() {
    let home = testkit::TempDir::new().unwrap();
    served_and_ended(home.path());

    let got = spans(home.path());
    let typed = typed_start(home.path());

    let main =
        |from, to, start: &str| (HARNESS_SESSION.to_owned(), from, to, start.to_owned(), true);
    let sub = |agent: &str, from, to, start: &str| {
        let run = format!("{HARNESS_SESSION}/{agent}");
        (run, from, to, start.to_owned(), true)
    };
    assert_eq!(
        got,
        [
            main(1, 4, typed),
            main(5, 5, typed),
            main(6, 6, "subagent_start"),
            main(7, 8, "subagent_end"),
            main(9, 10, "compaction"),
            main(11, 11, typed),
            main(12, 16, "subagent_start"),
            main(17, 18, "subagent_end"),
            // The call that continues `afg` starts its subagent, and its
            // interim background-end line at 21 splits nothing.
            main(19, 22, "subagent_start"),
            main(23, 24, "subagent_end"),
            sub("abg", 1, 6, "writer_start"),
            sub("afg", 1, 2, "writer_start"),
            // Reopened, and closed once more at the second line.
            sub("afg", 3, 7, "after_run_end"),
        ]
    );
    assert_eq!(
        causes(home.path()),
        [
            "background_end",
            "background_end",
            "harness_session_end",
            "subagent_result"
        ]
    );
    parinn(home.path(), &["rebuild"]);
    assert_eq!(spans(home.path()), got);
    parinn(home.path(), &["verify"]);
    let text = parinn(home.path(), &["landmark", "list"]);
    assert_eq!(text.lines().count(), got.len(), "{text}");
}
