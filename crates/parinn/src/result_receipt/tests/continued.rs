//! REC-02 and REC-29 on Claude Code 2.1.337's recorded subagents: a
//! subagent run a `SendMessage` tool result continues, by
//! `resumedAgentId` and `revivedAgentId`, has a parent link naming no
//! tool call and counts as holding a call run in the background, while a
//! subagent run only an `Agent` tool result names keeps its parent link
//! (ASM-24, OQ-60).

use std::path::Path;

use record::id::WriterId;

use super::*;
use crate::result_receipt::between::{Check, Parent, RunId};
use crate::result_receipt::check_events::CallInterval;

/// The 2.1.337 recordings' transcript root.
const PROJECTS: &str = "testdata/claude-code/2.1.337/transcripts/projects";

/// Copies every transcript of the recorded project `project` under the
/// process's default transcript root, its subagents' with it, without
/// its `api-request-blob` lines: each copies a request's messages, and
/// the record read today takes a `tool_use` block in one as a call that
/// names no tool call and runs on, which alone would leave every result
/// unbound and hide what REC-02 and REC-29 decide. Each kept line is
/// `edit`ed.
fn copy_project(p: &Process, project: &str, edit: &dyn Fn(&str) -> String) {
    let from = testkit::repo_root().join(PROJECTS).join(project);
    let to = p.dir.path().join(".claude").join("projects").join(project);
    copy_tree(&from, &to, edit);
}

fn copy_tree(from: &Path, to: &Path, edit: &dyn Fn(&str) -> String) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target, edit);
        } else {
            let text = fs::read_to_string(entry.path()).unwrap();
            let kept: String = text
                .lines()
                .filter(|l| !l.starts_with("{\"type\":\"api-request-blob\""))
                .map(|l| format!("{}\n", edit(l)))
                .collect();
            fs::write(target, kept).unwrap();
        }
    }
}

/// What REC-29 reads of the record after `parinn ingest --all` of the
/// recorded project `project`, in a process of its own.
fn replayed(project: &str) -> Recorded {
    replayed_with(project, &str::to_owned)
}

/// [`replayed`], each line of the recording `edit`ed first.
fn replayed_with(project: &str, edit: &dyn Fn(&str) -> String) -> Recorded {
    let p = Process::new();
    copy_project(&p, project, edit);
    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();

    read_record(&store, &key, &[], &mut || {}).unwrap().recorded
}

/// The writer whose lines name the run `agent` of the recording, none
/// for its main run.
fn writer_of(recorded: &Recorded, agent: Option<&str>) -> WriterId {
    recorded
        .named
        .iter()
        .find(|(_, (_, a))| a.as_deref() == agent)
        .map(|(w, _)| *w)
        .unwrap()
}

/// The call `id` of the log of `writer`.
fn call<'r>(recorded: &'r Recorded, writer: WriterId, id: &str) -> &'r CallInterval {
    recorded.runs[&writer]
        .iter()
        .find(|c| c.tool_use_id == id)
        .unwrap()
}

/// A check of the call `id` in the log of `writer`, whose worktree
/// matches keep no hook order and no worktree digest, so only REC-29's
/// (c) can show another run apart from it.
fn check<'r>(recorded: &'r Recorded, writer: WriterId, id: &str) -> Check<'r> {
    Check {
        run: &recorded.named[&writer],
        writer,
        call: call(recorded, writer, id),
        orders: (None, None),
        digest: None,
    }
}

fn run_of(recorded: &Recorded, agent: Option<&str>) -> RunId {
    recorded.named[&writer_of(recorded, agent)].clone()
}

#[test]
fn a_subagent_run_a_send_message_result_continues_orders_nothing_and_holds_a_background_call() {
    let recorded = replayed("-w-subagent-continue");
    let agent = Some("a7ce0a1c1ac816fee");
    let (main, sub) = (writer_of(&recorded, None), writer_of(&recorded, agent));
    let continued = &recorded.links.runs[&run_of(&recorded, agent)];

    assert_eq!(
        continued.parent,
        Parent::NamesNothing,
        "the Agent result and the SendMessage result both claim it (REC-02)"
    );
    assert!(continued.continued, "it holds a call run in the background");
    let index = recorded.links.index();
    let send = check(&recorded, main, "toolu_01BuXSqMrNqTmXvhfNj7jfY8");
    let err = index.between(&send).unwrap_err();
    assert_eq!(
        (err.run, err.writers),
        (run_of(&recorded, agent), vec![sub]),
        "a call of its parent after the Agent result is not ordered before `echo two`"
    );
    for id in [
        "toolu_013zoZgPjxPq7S9N7YdeUb5A",
        "toolu_01E46F3seCBvCsdQgjzQRguP",
    ] {
        let err = index.between(&check(&recorded, sub, id)).unwrap_err();
        assert_eq!(
            err.run,
            run_of(&recorded, agent),
            "{id} lies in the continued run, so it binds as clean nowhere"
        );
    }
}

#[test]
fn a_subagent_run_only_its_agent_result_names_keeps_its_parent_link() {
    let recorded = replayed("-w-subagent-default");
    let agent = Some("ac826669af858a3cf");
    let (main, sub) = (writer_of(&recorded, None), writer_of(&recorded, agent));
    let run = &recorded.links.runs[&run_of(&recorded, agent)];

    assert_eq!(
        run.parent,
        Parent::Names {
            writer: main,
            call: "toolu_01DKFKYv2awbULkPX6T3GeBo".to_owned(),
        }
    );
    assert!(!run.continued);
    let index = recorded.links.index();
    let bash = check(&recorded, sub, "toolu_01C9ij2zGcJim18z1KXKK9Hc");
    assert_eq!(
        index.between(&bash),
        Ok(()),
        "its parent's only call is the Agent call it descends from (REC-29 (c))"
    );
}

#[test]
fn a_continuing_agent_id_that_does_not_read_is_counted_as_unread() {
    let recorded = replayed_with("-w-subagent-continue", &|l| {
        l.replace(
            "\"resumedAgentId\":\"a7ce0a1c1ac816fee\"",
            "\"resumedAgentId\":7",
        )
    });

    assert_eq!(
        recorded
            .unread
            .iter()
            .filter(|u| **u == "a tool result's continuing agent id does not read")
            .count(),
        1
    );
    let run = &recorded.links.runs[&run_of(&recorded, Some("a7ce0a1c1ac816fee"))];
    assert!(run.continued, "its revivedAgentId still names it");
}
