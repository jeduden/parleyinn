use super::*;
use crate::{PromptCommitment, PromptState, Store};
use record::commitment::{CommitmentKey, commit};
use record::digest::Digest;
use record::event::{EventKind, Provenance};
use testkit::TempDir;

use crate::source::Position;

fn event(kind: EventKind, content: serde_json::Value) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::Structural,
        content,
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    }
}

fn place(line: u64) -> Place {
    Place {
        line,
        offset: (line - 1) * 10,
        length: 10,
        uuid: None,
    }
}

/// Holds the unused prompt commitment `p1` of the harness session `s`.
fn commits(store: &mut Store) {
    let key = CommitmentKey::from_bytes([9; 32]);
    let observation = crate::Observation {
        hook: "UserPromptSubmit".to_owned(),
        harness_session: "s".to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: None,
        source: None,
        prompt_id: Some("p1".to_owned()),
        attended: true,
        ancestry: None,
        harness: None,
        at: 1,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    };
    let commitment = PromptCommitment {
        harness_session: "s".to_owned(),
        prompt_id: "p1".to_owned(),
        commitment: commit(&key, &json!("hello")).unwrap(),
        key,
        used: false,
    };
    store
        .hold_observation(&observation, Some(&commitment))
        .unwrap();
}

fn used(store: &Store) -> bool {
    match store.prompt_commitment("s", "p1").unwrap() {
        Some(PromptState::Held(held)) => held.used,
        other => panic!("{other:?}"),
    }
}

/// PRV-08, I10: the match names the event of the line it follows from,
/// and uses up the commitment, or the line is not recorded either.
#[test]
fn what_follows_from_a_line_is_appended_with_it_or_neither_is() {
    let (run, device) = (WriterId::derive(&[1; 32]), WriterId::derive(&[2; 32]));
    for refused in [false, true] {
        let dir = TempDir::new().unwrap();
        let mut store = Store::open(&dir.path().join("store.db")).unwrap();
        commits(&mut store);
        let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
        if refused {
            store
                .conn
                .execute_batch(
                    "CREATE TRIGGER refusing BEFORE INSERT ON events
                     WHEN NEW.kind = 'repeat_owner'
                     BEGIN SELECT RAISE(ABORT, 'refused'); END",
                )
                .unwrap();
        }
        let line = |n: u64| event(EventKind::TranscriptLine, json!({"line": n}));
        let follows = Follows {
            writer: device,
            events: vec![
                Following {
                    line: Some(1),
                    event: event(EventKind::PromptMatch, json!({"prompt_id": "p1"})),
                },
                Following {
                    line: None,
                    event: event(EventKind::RepeatOwner, json!({"owner": "o"})),
                },
            ],
            used: vec![("s".to_owned(), "p1".to_owned())],
        };
        let to = Position {
            offset: 20,
            prefix: Digest::of(&[b"prefix"]),
            lines: 2,
            seen: 20,
        };

        let appended = store.append_lines_refusing(
            run,
            &[line(1), line(2)],
            &[place(1), place(2)],
            &[false, true],
            source.id,
            &to,
            Along {
                refused: &[],
                follows: Some(&follows),
            },
        );

        let said: Vec<serde_json::Value> = store
            .log(device)
            .unwrap()
            .into_iter()
            .map(|e| e.content.unwrap())
            .collect();
        assert_eq!(used(&store), !refused);
        if refused {
            assert!(appended.is_err());
            assert!(said.is_empty() && store.log(run).unwrap().is_empty());
            assert_eq!(
                store.source("/t/a.jsonl").unwrap().unwrap().position,
                Position::start()
            );
        } else {
            let second = appended.unwrap()[1].to_string();
            let named = json!({"prompt_id": "p1", "event": second});
            assert_eq!(said, [named, json!({"owner": "o"})]);
        }
    }
}
