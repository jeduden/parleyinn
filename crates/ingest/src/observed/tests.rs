use store::{Observation, Side, WorktreeMatch, WorktreeMatchState};

use super::*;

fn held(id: i64, hook: &str, session: &str) -> Held {
    Held {
        id,
        observation: Observation {
            hook: hook.into(),
            harness_session: session.into(),
            transcript_path: format!("/t/{session}.jsonl"),
            cwd: "/w".into(),
            offset: Some(10),
            source: None,
            prompt_id: None,
            attended: false,
            ancestry: None,
            harness: None,
            at: 1,
            hook_order: None,
            worktree_digest: None,
            worktree_match: None,
        },
        appended: false,
        taken: false,
    }
}

#[test]
fn a_session_start_with_source_fork_is_a_fork_observation() {
    let mut fork = held(1, "SessionStart", "f");
    fork.observation.source = Some("fork".into());
    let mut startup = held(2, "SessionStart", "s");
    startup.observation.source = Some("startup".into());
    let mut prompt = held(3, "UserPromptSubmit", "u");
    prompt.observation.source = Some("fork".into());

    let observed = Observed::of(vec![fork, startup, prompt]);

    assert_eq!(observed.forks(), BTreeSet::from(["f".to_owned()]));
}

#[test]
fn a_session_is_observed_once_a_session_start_read_its_ancestry() {
    let unread = held(1, "SessionStart", "s");
    let mut read = held(2, "SessionStart", "s");
    read.observation.ancestry = Some((1, false));
    let mut nested = held(3, "SessionStart", "n");
    nested.observation.ancestry = Some((2, true));
    let mut prompt = held(4, "UserPromptSubmit", "p");
    prompt.observation.ancestry = Some((1, false));

    let observed = Observed::of(vec![unread.clone(), read, nested, prompt]);

    assert_eq!(
        observed.session("s"),
        Session {
            ancestry_observed: true,
            nested: false
        }
    );
    assert_eq!(
        observed.session("n"),
        Session {
            ancestry_observed: true,
            nested: true
        }
    );
    assert_eq!(observed.session("p"), Session::default());
    assert_eq!(Observed::of(vec![unread]).session("s"), Session::default());
}

#[test]
fn the_attended_mark_is_read_from_the_prompts_own_hook_observation() {
    let mut attended = held(1, "UserPromptSubmit", "s");
    attended.observation.prompt_id = Some("p1".into());
    attended.observation.attended = true;
    let mut unattended = held(2, "UserPromptSubmit", "s");
    unattended.observation.prompt_id = Some("p2".into());
    let mut start = held(3, "SessionStart", "s");
    start.observation.prompt_id = Some("p3".into());
    start.observation.attended = true;

    let observed = Observed::of(vec![attended, unattended, start]);

    assert!(observed.attended("s", "p1"));
    assert!(!observed.attended("s", "p2"));
    assert!(!observed.attended("s", "p3"));
    assert!(!observed.attended("t", "p1"));
}

#[test]
fn pending_observations_are_a_sessions_not_yet_appended() {
    let mut appended = held(1, "SessionStart", "s");
    appended.appended = true;
    let observed = Observed::of(vec![
        appended,
        held(2, "UserPromptSubmit", "s"),
        held(3, "SessionStart", "t"),
    ]);

    let ids: Vec<i64> = observed.pending("s").iter().map(|h| h.id).collect();

    assert_eq!(ids, [2]);
}

#[test]
fn an_observation_event_holds_only_structural_fields() {
    let run = WriterId::derive(&[1; 32]);
    let mut start = held(1, "SessionStart", "s");
    start.observation.source = Some("fork".into());
    start.observation.ancestry = Some((1, false));
    assert_eq!(
        content(&start, run),
        json!({"hook": "SessionStart", "harness_session": "s", "run": run.to_string(),
               "offset": 10, "source": "fork", "harness_processes": 1, "nested": false})
    );
    let mut prompt = held(2, "UserPromptSubmit", "s");
    prompt.observation.prompt_id = Some("p".into());
    prompt.observation.offset = None;
    assert_eq!(
        content(&prompt, run),
        json!({"hook": "UserPromptSubmit", "harness_session": "s", "run": run.to_string(),
               "offset": null, "prompt_id": "p", "attended": false})
    );
}

#[test]
fn a_tool_calls_observation_event_holds_only_its_worktree_matchs_fields() {
    let run = WriterId::derive(&[1; 32]);
    let mut before = held(1, "PreToolUse", "s");
    before.observation.worktree_match = Some(WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side: Side::Before,
        commit_id: Some("a".repeat(40)),
        tree_id: Some("b".repeat(40)),
        state: WorktreeMatchState::Matches,
        agent_id: None,
    });
    assert_eq!(
        content(&before, run),
        json!({"hook": "PreToolUse", "harness_session": "s", "run": run.to_string(),
               "offset": 10, "tool_use_id": "toolu_1", "side": "before",
               "commit_id": "a".repeat(40), "tree_id": "b".repeat(40), "state": "matches"})
    );
    let mut after = held(2, "PostToolUse", "s");
    after.observation.worktree_match = Some(WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side: Side::After,
        commit_id: None,
        tree_id: None,
        state: WorktreeMatchState::Unknown,
        agent_id: None,
    });
    assert_eq!(
        content(&after, run),
        json!({"hook": "PostToolUse", "harness_session": "s", "run": run.to_string(),
               "offset": 10, "tool_use_id": "toolu_1", "side": "after", "state": "unknown"}),
        "no path and no command; the commit and the tree only once read"
    );
}

#[test]
fn a_subagents_tool_call_observation_event_holds_its_agent_id() {
    let run = WriterId::derive(&[1; 32]);
    let mut before = held(1, "PreToolUse", "s");
    before.observation.worktree_match = Some(WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side: Side::Before,
        commit_id: None,
        tree_id: None,
        state: WorktreeMatchState::Unknown,
        agent_id: Some("a666d62ff58fed26d".into()),
    });
    assert_eq!(
        content(&before, run),
        json!({"hook": "PreToolUse", "harness_session": "s", "run": run.to_string(),
               "offset": 10, "tool_use_id": "toolu_1", "side": "before",
               "state": "unknown", "agent_id": "a666d62ff58fed26d"})
    );
}

#[test]
fn a_start_or_end_observation_event_holds_its_hook_order() {
    let run = WriterId::derive(&[1; 32]);
    let mut end = held(1, "SessionEnd", "s");
    end.observation.hook_order = Some(7);
    end.observation.source = None;
    end.observation.ancestry = None;
    assert_eq!(
        content(&end, run),
        json!({"hook": "SessionEnd", "harness_session": "s", "run": run.to_string(),
               "offset": 10, "hook_order": 7})
    );
}

#[test]
fn a_start_observation_event_holds_its_worktree_digest_and_its_key_never_a_path() {
    let run = WriterId::derive(&[1; 32]);
    let mut start = held(1, "SessionStart", "s");
    start.observation.worktree_digest = Some(store::WorktreeDigest {
        digest: "d".repeat(64),
        key: "f".repeat(64),
    });
    let content = content(&start, run);
    assert_eq!(content["worktree_digest"], "d".repeat(64));
    assert_eq!(content["digest_key"], "f".repeat(64));
    assert!(!content.to_string().contains(&start.observation.cwd));
}
