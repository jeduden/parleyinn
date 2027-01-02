use administration::node::Node;
use record::id::Seq;
use serde_json::{Value, json};

use super::*;
use crate::tests::{DEV, Process};

/// A turn that calls `tool`, as its two transcript lines.
fn turn(tool: &str) -> String {
    let typed = json!({"type": "user", "sessionId": "t", "promptSource": "sdk",
        "message": {"content": "hi"}});
    let call = json!({"type": "assistant", "sessionId": "t", "message": {"content": [
        {"type": "tool_use", "id": "c", "name": tool, "input": {"file_path": "src/a.rs"}}]}});

    format!("{typed}\n{call}\n")
}

/// A node whose one run took three turns, the last still open.
struct Held {
    process: Process,
    writer: WriterId,
}

impl Held {
    fn new() -> Self {
        let process = Process::new();
        let text: String = ["Read", "Write", "Bash"].map(turn).concat();
        let path = process.transcript(&text);
        let (code, _, err) = process.invoke(&["ingest", "--path", &path], &DEV);
        assert_eq!(code, crate::EXIT_OK, "{err}");
        let writer = process.with_context(&DEV, |ctx| {
            let store = Store::open(&ctx.home().unwrap().store()).unwrap();
            store.ingested_runs().unwrap()[0].writer
        });

        Self { process, writer }
    }

    /// What is read from `from` until `take` has taken `most` spans or the
    /// deadline has `passed`: each one's first seq and tools.
    fn read(
        &self,
        from: Option<u64>,
        most: usize,
        passed: &dyn Fn() -> bool,
    ) -> Result<Vec<(u64, Value)>, LandmarksError> {
        self.read_after(from, most, passed, || ())
    }

    /// As [`Self::read`], once `before` has run on the store it opened.
    fn read_after(
        &self,
        from: Option<u64>,
        most: usize,
        passed: &dyn Fn() -> bool,
        before: impl Fn(),
    ) -> Result<Vec<(u64, Value)>, LandmarksError> {
        self.process.with_context(&DEV, |ctx| {
            let home = ctx.home().unwrap();
            let store = Store::open(&home.store()).unwrap();
            let node = Node::find(&home, &store).unwrap();
            let quarantine = Quarantine::load(&store, node.personal_room()).unwrap();
            let reader = Reader {
                device_key: node.device().public(),
            };
            before();
            let from = from.map(|n| Address::new(self.writer, Seq::new(n).unwrap()));
            let mut taken = Vec::new();
            reader.read(
                (&store, &[self.writer].into()),
                from,
                &quarantine,
                &mut |span| {
                    taken.push((span.from.get(), span.headline.to_value()["tools"].clone()));
                    taken.len() < most
                },
                passed,
            )?;

            Ok(taken)
        })
    }
}

#[test]
fn each_closed_span_s_landmark_is_read_newest_first() {
    let all = Held::new().read(None, 9, &|| false).unwrap();

    assert_eq!(all, [(3, json!({"Write": 1})), (1, json!({"Read": 1}))]);
}

#[test]
fn a_read_goes_on_from_the_span_asked_for_and_stops_when_told() {
    let held = Held::new();

    assert_eq!(held.read(Some(2), 9, &|| false).unwrap().len(), 1);
    assert_eq!(held.read(None, 1, &|| false).unwrap().len(), 1);
    // Event 5 lies in the open span.
    for none in [5, 99] {
        let gone = held.read(Some(none), 9, &|| false);
        assert!(matches!(gone, Err(LandmarksError::NoSuchSpan)), "{none}");
    }
}

#[test]
fn a_read_whose_deadline_passes_says_so() {
    let held = Held::new();
    let mut checks = 0;
    let left = std::cell::Cell::new(0_usize);
    let passed = || left.replace(left.get().saturating_sub(1)) == 0;
    loop {
        left.set(checks);
        match held.read(None, 9, &passed) {
            Ok(all) => break assert_eq!(all.len(), 2, "never a part"),
            Err(e) => assert!(matches!(e, LandmarksError::TimedOut), "{e:?}"),
        }
        checks += 1;
        assert!(checks < 1000, "the read never ends");
    }

    assert!(checks > 2, "each span's read looks at it too: {checks}");
}

#[test]
fn what_failed_to_read_is_told_by_its_cause() {
    let e = IngestError::Admin(administration::AdminError::NoHome);
    let cause = e.to_string();

    let told = not_read(e);
    assert_eq!(std::error::Error::source(&told).unwrap().to_string(), cause);
    let late = not_read(IngestError::DeadlinePassed);
    assert!(matches!(late, LandmarksError::TimedOut), "{late:?}");
}

#[test]
fn a_call_s_deadline_has_not_passed_as_it_starts() {
    Held::new().process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = Store::open(&home.store()).unwrap();
        let node = Node::find(&home, &store).unwrap();
        let device_key = node.device().public();

        assert!(!Reader { device_key }.deadline()());
    });
}

/// I6: a store that does not read fails the call, whichever read meets it.
#[test]
fn a_store_that_does_not_read_lists_no_landmarks_as_if_there_were_none() {
    for table in ["seats", "events"] {
        let held = Held::new();
        let broken = held.process.parinn_home().join("store.db");
        let read = held.read_after(None, 9, &|| false, || {
            let conn = rusqlite::Connection::open(&broken).unwrap();
            let drop = format!("PRAGMA foreign_keys = OFF; DROP TABLE {table};");
            conn.execute_batch(&drop).unwrap();
        });

        assert!(
            matches!(read, Err(LandmarksError::Unread(_))),
            "{table}: {read:?}"
        );
    }
}

/// LMK-02: each field is shown under its own name.
#[test]
fn a_headline_shows_what_the_landmark_counted() {
    let shown = Held::new().process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = Store::open(&home.store()).unwrap();
        let node = Node::find(&home, &store).unwrap();
        let keys = DeviceKeys::load(&store, &node.device().public()).unwrap();
        let writer = store.ingested_runs().unwrap()[0].writer;
        let quarantine = Quarantine::load(&store, node.personal_room()).unwrap();
        let spans = landmark::closed_spans(&store, &keys, &[writer].into(), &|| false).unwrap();
        let (span, turn) = spans.last().unwrap();
        let mut read = landmark::read(&store, span, &quarantine, &|| false).unwrap();
        (read.errors, read.purged) = (2, 3);
        headline(&read, *turn)
    });

    let one = |name: &str| Names {
        shown: vec![(name.to_owned(), 1)],
        left_out: 0,
    };
    let wanted = StructuralHeadline {
        turns: Some((1, 1)),
        events: vec![("transcript_line", 2)],
        tools: one("Read"),
        files: one("src/a.rs"),
        errors: 2,
        purged: 3,
    };
    assert_eq!(shown, wanted);
}
