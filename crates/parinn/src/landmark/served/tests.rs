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
        self.process.with_context(&DEV, |ctx| {
            let home = ctx.home().unwrap();
            let store = Store::open(&home.store()).unwrap();
            let node = Node::find(&home, &store).unwrap();
            let quarantine = Quarantine::load(&store, node.personal_room()).unwrap();
            let reader = Reader {
                device_key: node.device().public(),
            };
            let from = from.map(|n| Address::new(self.writer, Seq::new(n).unwrap()));
            let mut taken = Vec::new();
            reader.read_until(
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
        assert_eq!(gone, Err(LandmarksError::NoSuchSpan), "{none}");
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
        let Err(e) = held.read(None, 9, &passed) else {
            break;
        };
        assert_eq!(e, LandmarksError::TimedOut);
        checks += 1;
    }

    assert!(checks > 2, "each span's read looks at it too: {checks}");
}

#[test]
fn what_failed_to_read_is_told_by_its_cause() {
    let e = IngestError::Admin(administration::AdminError::NoHome);
    let cause = e.to_string();

    assert_eq!(not_read(e), LandmarksError::Unread(cause));
    assert_eq!(
        not_read(IngestError::DeadlinePassed),
        LandmarksError::TimedOut
    );
}

#[test]
fn the_reader_hands_the_server_every_closed_span() {
    let held = Held::new();
    held.process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = Store::open(&home.store()).unwrap();
        let node = Node::find(&home, &store).unwrap();
        let quarantine = Quarantine::load(&store, node.personal_room()).unwrap();
        let reader = Reader {
            device_key: node.device().public(),
        };
        let mut taken = 0;

        let read = reader.read(
            &store,
            &[held.writer].into(),
            None,
            &quarantine,
            &mut |_| {
                taken += 1;
                true
            },
        );

        assert_eq!((read, taken), (Ok(()), 2));
    });
}
