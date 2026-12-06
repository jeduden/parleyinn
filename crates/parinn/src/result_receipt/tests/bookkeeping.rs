//! REC-26 and REC-29 on Claude Code 2.1.337's recorded `subagent-continue`
//! flow, whose main transcript holds `api-request-blob` lines copying the
//! request's messages, a `SendMessage` tool call and two tool results
//! among them: a bookkeeping line makes no call, so its copies change no
//! check's decision, and it stays in the record verbatim and untrusted.

use std::collections::BTreeMap;
use std::path::Path;

use administration::origin::Origin;
use administration::trust_policy::{Input, TrustLevel, trust_level};
use ingest::BOOKKEEPING;
use record::event::{EventKind, Provenance};

use super::*;
use crate::result_receipt::between::{Check, RunId};

/// The recorded flow, under the 2.1.337 recordings' transcript root.
const FLOW: &str = "testdata/claude-code/2.1.337/transcripts/projects/-w-subagent-continue";

/// Copies every transcript of the flow under the process's default
/// transcript root, its subagent's with it, keeping each line `keep`
/// holds.
fn copy_tree(from: &Path, to: &Path, keep: &dyn Fn(&str) -> bool) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target, keep);
        } else {
            let text = fs::read_to_string(entry.path()).unwrap();
            let kept: String = text
                .lines()
                .filter(|l| keep(l))
                .map(|l| format!("{l}\n"))
                .collect();
            fs::write(target, kept).unwrap();
        }
    }
}

/// The process that ran `parinn ingest --all` over the flow's lines
/// `keep` holds, and what REC-29 reads of its record.
fn replayed(keep: &dyn Fn(&str) -> bool) -> (Process, Recorded) {
    let p = Process::new();
    let to = p.dir.path().join(".claude/projects/-w-subagent-continue");
    copy_tree(&testkit::repo_root().join(FLOW), &to, keep);
    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let recorded = read_record(&store, &key, &[], &mut || {}).unwrap().recorded;

    (p, recorded)
}

/// The line type of `text`, a transcript line.
fn line_type(text: &str) -> String {
    let line: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    line["type"].as_str().unwrap_or_default().to_owned()
}

fn is_blob(text: &str) -> bool {
    line_type(text) == "api-request-blob"
}

/// Each recorded call, by its run and tool-use id, in its writer's log
/// order: an unknown call has an empty tool-use id.
fn calls_by_run(recorded: &Recorded) -> BTreeMap<RunId, Vec<String>> {
    recorded
        .runs
        .iter()
        .map(|(writer, calls)| {
            let ids = calls.iter().map(|c| c.tool_use_id.clone()).collect();
            (recorded.named[writer].clone(), ids)
        })
        .collect()
}

/// REC-29's decision on each recorded call as a planned check, whose
/// worktree matches keep no hook order and no worktree digest: none, or
/// the run whose call counts as running between and whether it runs on.
fn decisions(recorded: &Recorded) -> BTreeMap<(RunId, String), Result<(), (RunId, bool)>> {
    let index = recorded.links.index();
    let mut decided = BTreeMap::new();
    for (writer, calls) in &recorded.runs {
        let run = &recorded.named[writer];
        for call in calls.iter().filter(|c| !c.tool_use_id.is_empty()) {
            let check = Check {
                run,
                writer: *writer,
                call,
                orders: (None, None),
                digest: None,
            };
            let decision = index.between(&check).map_err(|b| (b.run, b.still_running));
            decided.insert((run.clone(), call.tool_use_id.clone()), decision);
        }
    }

    decided
}

#[test]
fn a_tool_call_a_bookkeeping_line_copies_leaves_no_check_unbound() {
    let (_, full) = replayed(&|_| true);
    let (_, without) = replayed(&|l| !is_blob(l));

    let calls = calls_by_run(&full);
    assert!(
        calls
            .values()
            .flatten()
            .any(|id| id == "toolu_01BuXSqMrNqTmXvhfNj7jfY8"),
        "the replay holds the SendMessage call its assistant line made: {calls:?}"
    );
    assert!(
        calls.values().flatten().all(|id| !id.is_empty()),
        "the copied SendMessage tool call is no unknown call that runs on: {calls:?}"
    );
    assert_eq!(
        calls,
        calls_by_run(&without),
        "the copies add no call to any run"
    );
    assert_eq!(
        decisions(&full),
        decisions(&without),
        "no check's decision changes for the copies"
    );
    assert!(full.unread.is_empty(), "{:?}", full.unread);
}

#[test]
fn a_bookkeeping_line_stays_in_the_record_verbatim_and_untrusted() {
    let (p, _) = replayed(&|_| true);
    let mut recorded_lines: Vec<String> = Vec::new();
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    for run in store.ingested_runs().unwrap() {
        for event in store.log(run.writer).unwrap() {
            let header = &event.link.header;
            let text = event.content.as_ref().and_then(|c| c["text"].as_str());
            let Some(text) = text.filter(|t| BOOKKEEPING.contains(&line_type(t).as_str())) else {
                continue;
            };
            assert_eq!(header.kind, EventKind::TranscriptLine, "{text}");
            let metadata = ["atis-latch", "cost-state", "mode"];
            let class = if metadata.contains(&line_type(text).as_str()) {
                Provenance::HarnessMeta
            } else {
                Provenance::HarnessText
            };
            assert_eq!(header.provenance, class, "{text}");
            let witnessed = Input {
                provenance: &header.provenance,
                kind: header.kind,
                origin: Origin::Witnessed,
                device_seat: false,
                launcher_signed: false,
                interactive: true,
                prompt_matched: false,
                attended: false,
            };
            assert_eq!(
                trust_level(&witnessed),
                TrustLevel::Untrusted,
                "untrusted even as live ingest records it: {text}"
            );
            recorded_lines.push(text.to_owned());
        }
    }

    let mut flow_lines: Vec<String> = Vec::new();
    let root = testkit::repo_root().join(FLOW);
    for path in [
        root.join("43791e47-12f2-488d-aada-dcc9b5104b0d.jsonl"),
        root.join("43791e47-12f2-488d-aada-dcc9b5104b0d/subagents/agent-a7ce0a1c1ac816fee.jsonl"),
    ] {
        let text = fs::read_to_string(path).unwrap();
        flow_lines.extend(
            text.lines()
                .filter(|l| BOOKKEEPING.contains(&line_type(l).as_str()))
                .map(str::to_owned),
        );
    }
    recorded_lines.sort();
    flow_lines.sort();
    assert_eq!(
        flow_lines.iter().filter(|l| is_blob(l)).count(),
        8,
        "the flow's request copies"
    );
    assert_eq!(recorded_lines, flow_lines, "each is recorded verbatim");
}
