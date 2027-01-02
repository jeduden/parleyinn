use super::*;
use serde_json::json;

#[test]
fn a_main_transcript_s_lines_belong_to_its_harness_session_s_main_run() {
    let defaults = Defaults::of(Path::new("/p/-w-a/s1.jsonl"));

    let main = RunKey {
        agent_id: None,
        harness_session: "s1".into(),
    };
    assert_eq!(defaults.own(), main);
    assert_eq!(defaults.key(&json!({"type": "mode"})), main);
    assert_eq!(defaults.key(&json!({"agentId": ""})), main);
}

#[test]
fn a_subagent_transcript_s_lines_belong_to_its_agent_s_run() {
    let defaults = Defaults::of(Path::new("/p/-w-a/s1/subagents/agent-a1.jsonl"));

    let sub = |a: &str| RunKey {
        agent_id: Some(a.into()),
        harness_session: "s1".into(),
    };
    assert_eq!(defaults.own(), sub("a1"));
    assert_eq!(defaults.key(&json!({"type": "last-prompt"})), sub("a1"));
    // A transcript holding several agents splits by run.
    assert_eq!(defaults.key(&json!({"agentId": "a2"})), sub("a2"));
}

#[test]
fn only_a_subagents_directory_names_a_subagent() {
    let elsewhere = Defaults::of(Path::new("/p/agent-a1.jsonl"));
    let unnamed = Defaults::of(Path::new("/p/s1/subagents/agent-.jsonl"));

    assert_eq!(elsewhere.own().agent_id, None);
    assert_eq!(elsewhere.own().harness_session, "agent-a1");
    assert_eq!(unnamed.own().agent_id, None);
    assert_eq!(Defaults::of(Path::new("")).own().harness_session, "");
}

#[test]
fn a_harness_session_s_subagents_have_their_transcripts_in_its_own_directory() {
    let found = subagents(Path::new("/p/-w-a/s1.jsonl"));

    assert_eq!(found, Path::new("/p/-w-a/s1/subagents"));
    let subagent = Defaults::of(&found.join("agent-a1.jsonl")).own();
    assert_eq!(subagent.agent_id.as_deref(), Some("a1"));
    assert_eq!(subagent.harness_session, "s1");
}

#[test]
fn a_run_s_main_run_is_its_harness_session_s_own() {
    let main = Defaults::of(Path::new("/p/-w-a/s1.jsonl")).own();
    let subagent = Defaults::of(Path::new("/p/-w-a/s1/subagents/agent-a1.jsonl")).own();

    assert_eq!(subagent.main_run(), main);
    assert_eq!(main.main_run(), main);
}

#[test]
fn a_run_name_is_shown_as_it_is_only_where_it_is_a_structural_field() {
    let run = |harness_session: &str, agent_id: Option<&str>| RunKey {
        agent_id: agent_id.map(str::to_owned),
        harness_session: harness_session.to_owned(),
    };

    assert_eq!(run("s-1", Some("a2")).shown(), "s-1/a2");
    assert_eq!(run("s", Some("a\u{1b}\n")).shown(), "<field:4107f4f6>");
    assert_eq!(run(&"s".repeat(161), None).shown(), "<field:1593e766>");
    // As a hash, no name is shown as it is.
    assert_eq!(run("s", None).shown_as_hash(), "<field:043a7187>");
    assert_eq!(
        run("s", Some("a\u{1b}\n")).shown_as_hash(),
        "<field:4107f4f6>"
    );
}
