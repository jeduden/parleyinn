use super::super::tests::{fixture, line};
use super::*;
use crate::purge::{Refusal, Selected, carry_out, select};
use key::random::OsEntropy;
use record::commitment::{CommitmentKey, commit};
use record::event::EventKind;
use record::id::RoomId;
use serde_json::json;
use store::{IngestedRun, NewEvent, Observation, PromptCommitment};

/// Has `store` hold a prompt commitment of `id` in `session`, its hook
/// run at `at`.
pub(crate) fn prompted(store: &mut Store, session: &str, id: &str, at: u64) {
    held(store, session, id, Some(id), at);
}

/// Has `store` hold a prompt commitment of `id` in `session` that no hook
/// observation dates, as no hook leaves one.
pub(crate) fn undated(store: &mut Store, session: &str, id: &str) {
    held(store, session, id, None, 0);
}

/// Has `store` hold a prompt commitment of `id` in `session` with a hook
/// observation run at `at` that names the prompt `observed`.
fn held(store: &mut Store, session: &str, id: &str, observed: Option<&str>, at: u64) {
    let observation = Observation {
        hook: "UserPromptSubmit".to_owned(),
        harness_session: session.to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: None,
        source: None,
        prompt_id: observed.map(str::to_owned),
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
}

/// Has `writer` record a run of `session` that is the main one, or the
/// subagent run `agent`.
pub(crate) fn recorded_by(store: &mut Store, writer: WriterId, session: &str, agent: Option<&str>) {
    store
        .add_run(&IngestedRun {
            writer,
            path: format!("/t/{session}{}.jsonl", agent.unwrap_or_default()),
            harness_session: session.to_owned(),
            agent_id: agent.map(str::to_owned),
        })
        .unwrap();
}

/// I10: which room's policy ages a prompt commitment out turns on the
/// first of these, so not on which transcript was ingested first.
#[test]
fn the_main_writers_come_in_one_order_whichever_was_ingested_first() {
    let ids = [[1; 32], [2; 32], [3; 32]].map(|k| WriterId::derive(&k));
    let ordered = |ids: &[WriterId]| -> Vec<WriterId> {
        let mut f = fixture();
        for (n, id) in ids.iter().enumerate() {
            let run = IngestedRun {
                writer: *id,
                path: format!("/t/{n}.jsonl"),
                harness_session: "both".to_owned(),
                agent_id: None,
            };
            f.store.add_run(&run).unwrap();
        }
        let main = main_writers(&f.store).unwrap();
        main["both"].iter().copied().collect()
    };
    let backwards = [ids[2], ids[1], ids[0]];

    assert_eq!(ordered(&ids).len(), 3);
    assert_eq!(ordered(&ids), ordered(&backwards));
}

#[test]
fn a_scope_takes_the_prompt_commitments_recorded_inside_it() {
    let mut f = fixture();
    let (main, subagent) = (f.ingest.writer, WriterId::derive(&[7; 32]));
    recorded_by(&mut f.store, main, "inside", None);
    recorded_by(&mut f.store, subagent, "inside", Some("a1"));
    for (session, id, at) in [
        ("inside", "p1", 10),
        ("inside", "p2", 99),
        ("other", "p3", 20),
    ] {
        prompted(&mut f.store, session, id, at);
    }
    undated(&mut f.store, "inside", "p4");
    let found = |scope: &Scope, writers: &[WriterId]| {
        inside(&f.store, scope, &writers.iter().copied().collect()).unwrap()
    };
    let ids = |scope: Scope, writers: &[WriterId]| -> Vec<String> {
        let (names, _) = found(&scope, writers);
        names.into_iter().map(|(_, id)| id).collect()
    };

    let room = Scope::Room(RoomId::derive(&[1; 32], &[1; 16]));
    assert_eq!(ids(room, &[subagent, main]), ["p1", "p2", "p4"]);
    let none: [&str; 0] = [];
    assert_eq!(ids(Scope::Writer(subagent), &[subagent]), none, "no prompt");
    let before = Scope::before("1970-01-01T00:00:20Z").unwrap();
    assert_eq!(found(&before, &[]).1, 1, "p4 has no time to compare");
    assert_eq!(ids(before, &[]), ["p1"], "the one before the window ends");
    let all = ["p1", "p2", "p4", "p3"];
    assert_eq!(ids(Scope::Provenance(Provenance::User), &[]), all);
    let web = Scope::Provenance(Provenance::Web);
    assert_eq!(found(&web, &[]).1, 0, "a class needs no time");
    assert_eq!(ids(web, &[]), none);
}

#[test]
fn a_selection_names_the_prompt_commitments_its_scope_takes() {
    let mut f = fixture();
    let event = NewEvent {
        provenance: Provenance::User,
        ..line(5, EventKind::TranscriptLine)
    };
    f.store.append(f.ingest.writer, &[event]).unwrap();
    prompted(&mut f.store, "s", "p1", 1);

    let selected = select(&f.store, &Scope::Provenance(Provenance::User)).unwrap();

    let Selected::Ready(selection) = selected else {
        panic!("refused: {selected:?}");
    };
    assert_eq!(
        selection.prompt_commitments,
        [("s".to_owned(), "p1".to_owned())]
    );
}

/// SEC-31: a prompt commitment confirms a guess at the prompt whether or
/// not a line was ever matched to it, so a scope that holds nothing else
/// is purged all the same.
#[test]
fn a_scope_that_holds_only_a_prompt_commitment_is_purged() {
    let mut f = fixture();
    prompted(&mut f.store, "s", "p1", 1);
    let scope = Scope::before("1970-01-02").unwrap();

    let Selected::Ready(selection) = select(&f.store, &scope).unwrap() else {
        panic!("refused though a prompt commitment is left");
    };

    assert_eq!(selection.plans, []);
    let done = carry_out(
        &mut f.store,
        &f.node,
        &selection.plans,
        None,
        &selection.prompt_commitments,
        &mut OsEntropy,
    )
    .unwrap();
    assert_eq!((done.erased, done.prompt_commitments), (0, 1));
    let nothing = Selected::Refused(vec![Refusal::NothingSelected]);
    assert_eq!(select(&f.store, &scope).unwrap(), nothing);
}
