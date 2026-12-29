use super::*;
use crate::{Address, CommitmentKey, NewEvent, Observation, PromptCommitment, PromptState};
use record::commitment::commit;
use record::event::Provenance;
use record::id::{Seq, WriterId};
use serde_json::json;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// Writer 1's events `first` to `last`.
fn range(first: u64, last: u64) -> Erase {
    Erase {
        writer: writer(1),
        first: Seq::new(first).unwrap(),
        last: Seq::new(last).unwrap(),
    }
}

fn event(n: u8, kind: EventKind, content: Value) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::User,
        content,
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

/// A transcript line carrying the prompt id `id`, padded to `pad` bytes.
fn line(n: u8, id: &str, pad: usize) -> NewEvent {
    let text = json!({"promptId": id, "pad": "x".repeat(pad)}).to_string();

    event(n, EventKind::TranscriptLine, json!({"text": text}))
}

/// A store whose content above 200 bytes goes to the payload store,
/// writer 1 holding `events`.
fn filled(dir: &TempDir, events: &[NewEvent]) -> Store {
    let mut store = Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(200);
    store.append(writer(1), events).unwrap();
    store
}

/// Has the store hold a prompt commitment of `id` in `session`, its hook
/// run at `at`, used up when `used`.
fn prompted(store: &mut Store, session: &str, id: &str, at: u64, used: bool) {
    let observation = Observation {
        hook: "UserPromptSubmit".to_owned(),
        harness_session: session.to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: None,
        source: None,
        prompt_id: Some(id.to_owned()),
        attended: true,
        ancestry: None,
        harness: None,
        at,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    };
    let key = CommitmentKey::from_bytes([9; 32]);
    let commitment = PromptCommitment {
        harness_session: session.to_owned(),
        prompt_id: id.to_owned(),
        commitment: commit(&key, &json!(id)).unwrap(),
        key,
        used: false,
    };
    store
        .hold_observation(&observation, Some(&commitment))
        .unwrap();
    if used {
        store
            .conn
            .execute(
                "UPDATE prompt_commitments SET used = 1
                 WHERE harness_session = ?1 AND prompt_id = ?2",
                [session, id],
            )
            .unwrap();
    }
}

fn name(session: &str, id: &str) -> PromptCommitmentName {
    (session.to_owned(), id.to_owned())
}

/// The prompt commitments the store still holds the key of.
fn held(store: &Store) -> Vec<PromptCommitmentName> {
    let held = store.held_prompt_commitments().unwrap();

    held.into_iter().map(|p| p.name).collect()
}

fn erased(used: bool) -> Option<PromptState> {
    Some(PromptState::Erased { used })
}

#[test]
fn a_held_prompt_commitment_is_listed_with_when_its_hook_ran() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &[]);
    prompted(&mut store, "s", "p2", 20, true);
    prompted(&mut store, "s", "p1", 10, false);
    store
        .conn
        .execute("DELETE FROM hook_observations WHERE at = 20", [])
        .unwrap();

    let held = store.held_prompt_commitments().unwrap();

    let listed = |id: &str, at| HeldPromptCommitment {
        name: name("s", id),
        at,
    };
    assert_eq!(held, [listed("p1", Some(10)), listed("p2", None)]);
}

#[test]
fn an_event_carries_the_prompt_id_of_its_own_field_and_of_its_line() {
    let ids = |content: Value| carried(&content).collect::<Vec<_>>();

    assert_eq!(ids(json!({"prompt_id": "own"})), ["own"]);
    assert_eq!(ids(json!({"text": "{\"promptId\":\"line\"}"})), ["line"]);
    assert!(ids(json!({"text": "quoting \"promptId\":\"p\""})).is_empty());
    assert!(ids(json!({"prompt_id": 7, "text": 7})).is_empty());
}

#[test]
fn a_purge_erases_the_commitment_of_each_prompt_id_a_purged_event_carries_matched_or_not() {
    let dir = TempDir::new().unwrap();
    let observation = json!({"hook": "UserPromptSubmit", "prompt_id": "p3"});
    let mut store = filled(
        &dir,
        &[
            line(1, "p1", 0),
            line(2, "p2", 300),
            event(3, EventKind::HookObservation, observation),
            line(4, "p4", 0),
        ],
    );
    prompted(&mut store, "s", "p1", 1, false);
    prompted(&mut store, "another", "p2", 1, true);
    prompted(&mut store, "s", "p3", 1, false);
    prompted(&mut store, "s", "p4", 1, false);

    let done = store.purge(writer(2), &[], &[range(1, 3)]).unwrap();

    assert_eq!((done.prompt_commitments, done.unread.len()), (3, 0));
    assert_eq!(held(&store), [name("s", "p4")]);
    assert_eq!(store.prompt_commitment("s", "p1").unwrap(), erased(false));
    let used = store.prompt_commitment("another", "p2").unwrap();
    assert_eq!(used, erased(true), "a later line is still a conflict");
}

#[test]
fn a_purge_erases_each_commitment_named_to_it_and_no_other_of_that_session_or_id() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &[line(1, "none", 0)]);
    for (session, id) in [("a", "p1"), ("a", "p2"), ("b", "p1")] {
        prompted(&mut store, session, id, 1, false);
    }

    let done = store
        .purge_unless_overtaken(
            writer(2),
            &[],
            &[range(1, 1)],
            &[name("a", "p1")],
            None,
            &|_| vec![],
        )
        .unwrap();

    assert_eq!(done.prompt_commitments, 1);
    assert_eq!(held(&store), [name("a", "p2"), name("b", "p1")]);
}

#[test]
fn an_event_that_cannot_be_read_is_counted_and_its_matched_prompt_still_erased() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &[line(1, "p1", 300), line(2, "p2", 0)]);
    let matched = json!({"event": Address::new(writer(1), Seq::FIRST).to_string(),
                         "prompt_id": "p1"});
    store
        .append(writer(2), &[event(3, EventKind::PromptMatch, matched)])
        .unwrap();
    prompted(&mut store, "s", "p1", 1, true);
    prompted(&mut store, "s", "p2", 1, true);
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();
    store
        .conn
        .execute(
            "UPDATE events SET content = 'promptId' WHERE writer = ?1 AND seq = 2",
            [writer(1).to_string()],
        )
        .unwrap();

    let done = store.purge(writer(2), &[], &[range(1, 2)]).unwrap();

    assert_eq!(
        (done.events, done.prompt_commitments, done.unread.len()),
        (2, 1, 2)
    );
    assert_eq!(held(&store), [name("s", "p2")]);
}

/// A prompt match may be kept in the payload store like any other
/// event, and may be damaged there: neither hides what it says in
/// silence (I6).
#[test]
fn a_prompt_match_kept_in_the_payload_store_is_read_and_one_that_cannot_be_counts() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir, &[line(1, "none", 0)]);
    let long = "p".repeat(300);
    let matched = json!({"event": Address::new(writer(1), Seq::FIRST).to_string(),
                         "prompt_id": long});
    store
        .append(writer(2), &[event(3, EventKind::PromptMatch, matched)])
        .unwrap();
    prompted(&mut store, "s", &long, 1, true);
    let (ids, unread) = store.carried_prompt_ids(&[range(1, 1)]).unwrap();
    assert_eq!((ids.contains(&long), unread.len()), (true, 0));

    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();
    let done = store.purge(writer(2), &[], &[range(1, 1)]).unwrap();

    assert_eq!((done.prompt_commitments, done.unread.len()), (0, 1));
}

/// A long harness session holds many prompts and many more hook
/// observations: reading them all again for each prompt would keep a
/// purge waiting for minutes.
#[test]
fn the_hook_observations_are_read_once_not_for_each_prompt() {
    let dir = TempDir::new().unwrap();
    let store = filled(&dir, &[]);
    let mut plan = store
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {HELD}"))
        .unwrap();

    let steps: Vec<String> = plan
        .query_map([], |r| r.get(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();

    assert!(steps.iter().any(|s| s.contains("MATERIALIZE")), "{steps:?}");
    let again = |s: &String| s.contains("CORRELATED") || s.starts_with("SEARCH o USING INDEX");
    assert!(!steps.iter().any(again), "{steps:?}");
}

/// REC-21: nothing is read of an event in a segment of an unsupported
/// format version, so a `prompt_id` it carries is not told: the event
/// counts as unread, as the scan for copies counts it.
#[test]
fn an_event_of_an_unsupported_segment_is_unread_and_names_no_prompt() {
    let dir = TempDir::new().unwrap();
    let named = json!({"event": format!("{}:1", writer(1)), "prompt_id": "p"});
    let store = {
        let mut store = filled(&dir, &[line(1, "p", 0)]);
        let matched = event(2, EventKind::PromptMatch, named);
        store.append(writer(2), &[matched]).unwrap();
        store
    };
    let told = || store.carried_prompt_ids(&[range(1, 1)]).unwrap();
    assert_eq!(told(), (BTreeSet::from(["p".to_owned()]), Unread::new()));

    let set = "UPDATE segments SET format_version = 9";
    store.conn.execute(set, []).unwrap();

    let (ids, unread) = told();
    assert_eq!((ids, unread.len()), (BTreeSet::new(), 2));
}
