//! A recall result that names a purged event holds a copy of it, so no
//! ingest records it (SEC-31).

use super::resume_and_forks::{observe_start, typed};
use super::*;

/// A line under `uuid` holding a recall result whose items are the
/// events `seqs` of the run `owner` recorded.
fn result_of(uuid: &str, owner: &Ingested, seqs: &[u64]) -> String {
    let item = |seq: &u64| {
        let at = record::id::Address::new(owner.writer, record::id::Seq::new(*seq).unwrap());
        json!({"address": at.full(&owner.room)})
    };
    let items: Vec<Value> = seqs.iter().map(item).collect();
    let result = json!({(record::recall_result::ENVELOPE_KEY): 1, "items": items}).to_string();

    format!(
        "{}\n",
        json!({"type": "x", "uuid": uuid, "content": result})
    )
}

/// [`result_of`] event `seq` alone, under `r<seq>`.
fn result(owner: &Ingested, seq: u64) -> String {
    result_of(&format!("r{seq}"), owner, &[seq])
}

/// A home whose one run recorded three lines, and that run.
fn recorded(dir: &TempDir) -> (Home, Ingested) {
    let home = home(dir);
    let parent = transcript(dir, &numbered("p", 1, 3));
    let owner = ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();

    (home, owner)
}

#[test]
fn a_recall_result_naming_a_purged_event_is_refused_and_one_naming_a_held_one_recorded() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let later = dir.path().join("later.jsonl");
    let whole = result(&owner, 1);
    let cut = format!("{}\n", &whole[..whole.len() - 6]);
    let both = result_of("both", &owner, &[2, 1]);
    std::fs::write(&later, format!("{whole}{}{cut}{both}", result(&owner, 2))).unwrap();

    let read = ingest_path(&home, &later, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!(
        (read.recall_results_refused, read.refused, read.events),
        (3, 0, 1),
        "{read:?}"
    );
    let store = Store::open(&home.store()).unwrap();
    let log = store.log(read.writer).unwrap();
    assert!(log[0].content.as_ref().unwrap().to_string().contains("r2"));
}

/// Entropy that runs `then` at the draw `left` counts down to, as another
/// command would between two steps of an ingest.
struct Between<F: FnMut()> {
    left: usize,
    then: F,
}

impl<F: FnMut()> key::random::Entropy for Between<F> {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), key::KeyError> {
        self.left = self.left.wrapping_sub(1);
        if self.left == 0 {
            (self.then)();
        }
        OsEntropy.fill(bytes)
    }
}

/// SEC-31: the purge lands after the ingest decided to record the recall
/// result, before it appends it.
#[test]
fn a_recall_result_planned_before_a_purge_is_read_again_and_refused() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    let ingest = |name: &str, entropy: &mut dyn Entropy| {
        let path = dir.path().join(name);
        std::fs::write(&path, result_of(name, &owner, &[1])).unwrap();
        ingest_path(&home, &path, &redactor(), entropy).unwrap()
    };
    // As many draws as this ingest makes, the last for the line's event.
    let mut counted = Between {
        left: 0,
        then: || {},
    };
    assert_eq!(ingest("counted.jsonl", &mut counted).events, 1);
    let mut racing = Between {
        left: 0_usize.wrapping_sub(counted.left),
        then: || purged(&home, owner.writer, 1),
    };

    let read = ingest("raced.jsonl", &mut racing);

    assert_eq!(
        (read.recall_results_refused, read.events),
        (1, 0),
        "{read:?}"
    );
    let store = Store::open(&home.store()).unwrap();
    assert_eq!(store.log(read.writer).unwrap(), []);
}

/// A line of the recorded harness session that ran one tool, `edit` made
/// to it.
fn recorded_line(number: usize, edit: impl FnOnce(&mut Value)) -> String {
    let session = "projects/-w-my-app/205beaae-e4b8-4798-a1aa-cdf50c807136.jsonl";
    let root = testkit::repo_root().join("testdata/claude-code/2.1.296/transcripts");
    let text = std::fs::read_to_string(root.join(session)).unwrap();
    let mut line = serde_json::from_str(text.lines().nth(number).unwrap()).unwrap();
    edit(&mut line);

    format!("{line}\n")
}

/// SEC-31 purges the recall results in an agent's tool results. What a
/// person typed, or the model wrote or called a tool with, may quote one:
/// that is their own text, and it is recorded (I1).
#[test]
fn only_a_line_that_may_be_a_tool_result_is_refused_for_the_event_it_names() {
    let dir = TempDir::new().unwrap();
    let (home, owner) = recorded(&dir);
    purged(&home, owner.writer, 1);
    let line: Value = serde_json::from_str(&result(&owner, 1)).unwrap();
    let quoted = line["content"].as_str().unwrap();
    observe_start(&home, "s1", false);
    let quotes = [
        typed(quoted, "p1", "typed"),
        recorded_line(33, |l| l["message"]["content"][0]["text"] = json!(quoted)),
        recorded_line(21, |l| {
            l["message"]["content"][0]["input"]["command"] = json!(quoted);
        }),
    ];
    let result = |edit: fn(&mut Value)| {
        recorded_line(22, |l| {
            l["message"]["content"][0]["content"] = json!(quoted);
            edit(l);
        })
    };
    let results = [
        result(|_| {}),
        // Its call is in no line this ingest reads, so its tool is unknown.
        result(|l| l["message"]["content"][0]["tool_use_id"] = json!("toolu_none")),
        // It drifted from its recorded shape.
        result(|l| l["type"] = json!("user_v9")),
    ];
    let path = dir.path().join("s1.jsonl");
    std::fs::write(&path, [&quotes[..], &results[..]].concat().concat()).unwrap();

    let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!(
        (read.events, read.recall_results_refused),
        (3, 3),
        "{read:?}"
    );
    let classes = super::resume_and_forks::classes(&home, read.writer);
    assert_eq!(classes, ["user", "assistant", "tool_call"]);
}
