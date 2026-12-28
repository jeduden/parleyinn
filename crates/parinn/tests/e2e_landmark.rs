//! `parinn landmark list` end to end (LMK-01): a harness session served
//! by its MCP server, its transcripts holding user turns, a compaction,
//! a subagent run in the foreground and one in the background with an
//! interim background-end line, and the foreground one continued, with
//! an interim line of its own. The lines' timestamps run backwards, so
//! whatever ordered anything by them would end the wrong spans. It
//! guards what `@LMK-01` asks while that scenario waits for `parinn run
//! join`.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use record::event::EventKind;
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
    append(&main, "");
    let hook = |event: &str, extra: (&str, &str)| {
        let mut input = json!({"session_id": HARNESS_SESSION, "transcript_path": main,
            "cwd": "/w/app", "hook_event_name": event});
        input[extra.0] = json!(extra.1);
        input
    };

    // Nested under another harness wherever this test runs, so no line
    // of it is ever classified `user` (PRV-15).
    // The budget is widened so that a slow machine drops neither hook
    // observation: without them no run end is recorded.
    let env = [("PARINN_TEST_HOOK_BUDGET_MS", "20000")];
    let mut harness = Harness::start_nested(home, core(), true, &env).unwrap();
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
    append(&afg, &afg_first);
    append(
        &subagents.join("agent-abg.jsonl"),
        &fixture("subagents/agent-abg.jsonl"),
    );
    append(&main, &main_first);
    let ended = |count: usize| {
        wait_until("the run ends to be recorded", || {
            Ok(open(home).is_some() && causes(home).len() == count)
        })
        .unwrap();
    };
    ended(2);
    // The interim line, read while the continued run's call still runs.
    append(&afg, &afg_running);
    append(&main, &main_interim);
    wait_until("the interim line to be read", || {
        Ok(lines_read(home, &main) == 22)
    })
    .unwrap();
    append(&afg, &afg_done);
    append(&main, &main_last);
    ended(3);
    harness
        .hook("SessionEnd", &hook("SessionEnd", ("reason", "other")))
        .unwrap();
    harness.stop().unwrap();

    main
}

/// Appends `lines` to `transcript`, as the harness does: the server that
/// polls it never sees it shorter.
fn append(transcript: &Path, lines: &str) {
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(transcript)
        .unwrap();
    file.write_all(lines.as_bytes()).unwrap();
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
    // Typed input the record does not classify `user`.
    let typed = "turn";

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
            // Each delegated task starts a turn, though its line does not
            // show the call that supplied it.
            sub("abg", 1, 6, "turn"),
            sub("afg", 1, 2, "turn"),
            // Reopened by the message that continues it, which names its
            // span although a run end was recorded before it, and closed
            // once more at the second line.
            sub("afg", 3, 7, "tool_turn"),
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
    // A line for each span, and one counting the purged lines.
    assert_eq!(text.lines().count(), got.len() + 1, "{text}");
}
