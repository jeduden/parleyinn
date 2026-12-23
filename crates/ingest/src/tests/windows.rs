//! Windowed ingest: what a source records does not depend on how much of
//! it is held at a time.

use super::*;
use record::event::EventKind;
use serde_json::json;
use store::Store;
use testkit::TempDir;

/// A seeded random source: each fill writes its own count.
#[derive(Default)]
struct Counting(u64);

impl key::random::Entropy for Counting {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), key::KeyError> {
        self.0 += 1;
        for (byte, count) in buf.iter_mut().zip(self.0.to_le_bytes().iter().cycle()) {
            *byte = *count;
        }
        Ok(())
    }
}

fn windowed(window_bytes: usize) -> Inputs {
    Inputs {
        window_bytes: Some(window_bytes),
        ..Inputs::default()
    }
}

/// A user's line, a subagent's, a turn end, a background-end line, a line
/// longer than a small window and, last, the line naming the account that
/// the first mentions.
fn text(upto: usize) -> String {
    let ended = "<task-notification>\n<task-id>a7</task-id>\n\
                 <tool-use-id>toolu_1</tool-use-id>\n<status>completed</status>\n\
                 <summary>done</summary>\n</task-notification>";
    let lines = [
        json!({"uuid": "u1", "text": "mail a@b.example"}),
        json!({"uuid": "u2", "agentId": "sub", "n": 1}),
        json!({"uuid": "u3", "type": "assistant", "message": {"stop_reason": "end_turn"}}),
        json!({"type": "user", "promptSource": "system", "version": "2.1.296",
            "origin": {"kind": "task-notification", "producer": "session-task"},
            "message": {"role": "user", "content": ended}}),
        json!({"uuid": "u5", "text": "x".repeat(600)}),
        json!({"uuid": "u6", "agentId": "sub", "n": 2}),
        json!({"attachment": {"type": "session_context",
            "context": {"userEmail": "a@b.example"}}}),
    ];
    lines.iter().take(upto).map(|l| format!("{l}\n")).collect()
}

/// `said` with each id masked: a run's seat is minted when its first
/// line is read, so its ids differ with the window's size.
fn masked(said: &str) -> String {
    let mut out = String::new();
    let mut hex = String::new();
    for c in said.chars().chain(['\n']) {
        if c.is_ascii_hexdigit() {
            hex.push(c);
            continue;
        }
        out += if hex.len() == 64 { "#" } else { &hex };
        hex.clear();
        out.push(c);
    }

    out
}

/// What the store holds of each writer, but for its chain, and of the
/// source.
fn record(home: &Home, path: &std::path::Path) -> String {
    let store = Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(home, &store).unwrap();
    let mut runs = store.ingested_runs().unwrap();
    runs.sort_by_key(|r| r.agent_id.clone());
    let mut writers: Vec<WriterId> = runs.iter().map(|r| r.writer).collect();
    writers.push(node.device_writer());
    let mut out = String::new();
    for writer in writers {
        for event in store.log(writer).unwrap() {
            let header = &event.link.header;
            // A certificate holds the keys and their signatures.
            if header.kind == EventKind::CertificateRecord || header.kind == EventKind::KeyEvent {
                continue;
            }
            out += &format!(
                "{:?} {:?} {:?} {:?} {:?}\n",
                header.kind,
                header.provenance,
                header.address.seq,
                event.content,
                event.transcript_timestamp,
            );
        }
        out += &format!("{:?}\n", store.segments(writer).unwrap());
    }
    for source in store.generations(&path.to_string_lossy()).unwrap() {
        out += &format!("{source:?}\n{:?}\n", store.placed(source.id).unwrap());
    }

    masked(&out)
}

/// What a source that grows, then is rewritten, records, read
/// `window_bytes` at a time.
fn recorded(dir: &TempDir, window_bytes: usize) -> (String, Vec<String>) {
    let home = Home::locate(
        Some(dir.path().join(format!("home{window_bytes}")).as_os_str()),
        None,
    )
    .unwrap();
    let path = dir.path().join("s1.jsonl");
    let mut entropy = Counting::default();
    let inputs = windowed(window_bytes);
    let mut reports = Vec::new();
    for text in [text(3), text(7), text(7).replace("\"n\":2", "\"n\":3")] {
        std::fs::write(&path, text).unwrap();
        let ingested = ingest_with(&home, &path, &redactor(), &inputs, &mut entropy).unwrap();
        reports.push(masked(&format!("{ingested:?}")));
    }

    (record(&home, &path), reports)
}

#[test]
fn a_window_at_a_time_records_what_the_whole_source_at_once_does() {
    let dir = TempDir::new().unwrap();

    let whole = recorded(&dir, usize::MAX);
    for window_bytes in [0, 1, 100, 300] {
        let got = recorded(&dir, window_bytes);
        assert_eq!(got.1, whole.1, "{window_bytes}");
        assert_eq!(got.0, whole.0, "{window_bytes}");
    }
    assert!(whole.0.contains("[REDACTED:account_email]"));
    assert!(whole.0.contains("CompletionEvent"));
}

#[test]
fn what_the_recorded_lines_say_is_kept_though_a_later_window_fails() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    ingest_path(&home, &transcript(&dir, "x\n"), &redactor(), &mut OsEntropy).unwrap();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.seq = 8 \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();
    let path = dir.path().join("long.jsonl");
    let ended = text(4).lines().last().unwrap().to_owned();
    let plain: String = (1..=8).map(|n| format!("line {n}\n")).collect();
    std::fs::write(&path, format!("{ended}\n{plain}")).unwrap();

    let err = ingest_with(&home, &path, &redactor(), &windowed(0), &mut OsEntropy).unwrap_err();

    assert!(matches!(err, IngestError::Partial { .. }), "{err}");
    let store = Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(&home, &store).unwrap();
    let said = store.log(node.device_writer()).unwrap();
    assert!(
        said.iter()
            .any(|e| e.link.header.kind == EventKind::CompletionEvent),
        "{err}"
    );
}

#[test]
fn the_newline_written_after_a_line_was_read_stays_in_the_consumed_prefix() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = transcript(&dir, "{\"a\":1}\n{\"b\":2}");
    let read = || ingest_with(&home, &path, &redactor(), &windowed(0), &mut OsEntropy).unwrap();
    assert_eq!(read().events, 2);

    std::fs::write(&path, "{\"a\":1}\n{\"b\":2}\n{\"c\":3}\n").unwrap();
    assert_eq!(read().events, 1);

    let again = read();
    assert_eq!((again.events, again.new_generation), (0, false));
}

/// A window that just holds the fork's line, and not the content an
/// event records of it.
const SNUG: usize = 1;

/// What a harness fork's transcript records after its owner's, the owner
/// read with `first` bytes a window and the fork with `then`: how many
/// repeat references and conflicts.
fn forked(first: usize, then: usize, changed: bool) -> (usize, usize) {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let line = |session: &str, text: &str| {
        json!({"uuid": "u1", "sessionId": session, "type": "assistant",
            "message": {"content": text}})
    };
    let mut text = "é and \"quoted\" ".repeat(400);
    let inputs = |window: usize| Inputs {
        payload: PayloadSettings {
            payload_threshold: 100,
        },
        forks: ["s2".to_owned()].into(),
        ..windowed(window)
    };
    let owner = dir.path().join("s1.jsonl");
    std::fs::write(&owner, format!("{}\n", line("s1", &text))).unwrap();
    ingest_with(&home, &owner, &redactor(), &inputs(first), &mut OsEntropy).unwrap();
    text.push_str(if changed { "other" } else { "" });
    let fork = dir.path().join("s2.jsonl");
    let forked = format!("{}\n", line("s2", &text));
    std::fs::write(&fork, &forked).unwrap();
    let then = if then == SNUG { forked.len() } else { then };

    let got = ingest_with(&home, &fork, &redactor(), &inputs(then), &mut OsEntropy).unwrap();

    (got.references, got.conflicts)
}

#[test]
fn a_repeat_of_a_long_line_is_told_as_a_repeat_of_a_short_one_is() {
    for (first, then) in [
        (usize::MAX, usize::MAX),
        (64, 64),
        (usize::MAX, 64),
        (64, usize::MAX),
        (usize::MAX, SNUG),
    ] {
        assert_eq!(forked(first, then, false), (1, 0), "{first} {then}");
        assert_eq!(forked(first, then, true), (0, 1), "{first} {then}");
    }
}

#[test]
fn a_long_line_still_being_written_is_recorded_once_its_newline_comes_nowhere_twice() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let long = json!({"text": "x".repeat(600)}).to_string();
    let path = transcript(&dir, &long);
    let read = || ingest_with(&home, &path, &redactor(), &windowed(100), &mut OsEntropy).unwrap();
    assert_eq!(read().events, 1);

    std::fs::write(&path, format!("{long}\n{long}\n")).unwrap();
    assert_eq!(read().events, 1);

    let again = read();
    assert_eq!((again.events, again.new_generation), (0, false));
}

#[test]
fn a_rewritten_source_is_compared_with_what_a_wider_window_recorded() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let long = "é and \"quoted\" ".repeat(400);
    let line = |session: &str, n: u64| {
        format!("{}\n", json!({"sessionId": session, "n": n, "text": long}))
    };
    let path = transcript(&dir, &[line("a", 1), line("a", 2)].concat());
    let inputs = |window| Inputs {
        payload: PayloadSettings {
            payload_threshold: 100,
        },
        ..windowed(window)
    };
    let read =
        |window| ingest_with(&home, &path, &redactor(), &inputs(window), &mut OsEntropy).unwrap();
    assert_eq!(read(usize::MAX).events, 2);
    std::fs::write(&path, [1, 2, 3].map(|n| line("b", n)).concat()).unwrap();

    let again = read(line("b", 1).len());

    assert_eq!((again.generation, again.events), (2, 1));
}
