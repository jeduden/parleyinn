use std::mem::MaybeUninit;

use administration::home::Home;
use administration::node::Node;
use key::random::{Entropy, OsEntropy};
use record::event::Provenance;
use store::{Beside, Store};

use super::*;
use crate::hook_handlers::tests::{hook, user_prompt_submit};
use crate::purge::erased::tests::{done, plan, writer};
use crate::purge::tests::counted;
use crate::purge::tests::prompt_commitments::back_up;
use crate::purge::tests::residue::stuck;
use crate::tests::{
    DEV, NOW, Process, audited, break_the_audit_log, mend_the_audit_log, transcript_in,
};
use crate::{EXIT_OK, settings};

const DAY: u64 = 86_400;

/// A policy file for every room's `unparsed` lines.
const EVERY_ROOM: &str = "[retention_policy.\"*\"]\nunparsed = 30\n";

fn open(p: &Process) -> (Home, Store, Node) {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();

    (home, store, node)
}

/// A store that holds nothing, beside no process's home.
fn no_events() -> (testkit::TempDir, Store) {
    let dir = testkit::TempDir::new().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();

    (dir, store)
}

/// The retention policies the process's settings hold.
fn policies_of(p: &Process) -> Vec<administration::retention::Policy> {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    p.with_context(&DEV, |ctx| {
        let in_force = settings::in_force(ctx, &home, &[]);

        policies(&in_force.resolved.settings)
    })
}

#[test]
fn the_policies_are_the_retention_keys_that_read_as_a_room_and_a_class() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    let (_, _, node) = open(&p);
    let room = node.personal_room();
    p.manage(&format!(
        "[retention_policy.\"*\"]\nweb = 30\n\"tool_result:Bash\" = 7\n\
         [retention_policy.\"{room}\"]\nuser = 365\n"
    ));

    let found = policies_of(&p);

    let shown: Vec<(String, Option<RoomId>, String, u64)> = found
        .into_iter()
        .map(|p| (p.key, p.room, p.class.name(), p.days))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "retention_policy.*.tool_result:Bash".to_owned(),
                None,
                "tool_result:Bash".to_owned(),
                7
            ),
            (
                "retention_policy.*.web".to_owned(),
                None,
                "web".to_owned(),
                30
            ),
            (
                format!("retention_policy.{room}.user"),
                Some(room),
                "user".to_owned(),
                365
            ),
        ]
    );
    let nothing = Process::new();
    assert!(policies_of(&nothing).is_empty());
}

#[test]
fn an_ingest_after_the_window_purges_the_aged_lines_naming_the_policy_audited_and_counted() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    transcript_in(&p, "-w-a", "a.jsonl", b"one\ntwo\n");
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    p.now = NOW + 31 * DAY;
    transcript_in(&p, "-w-b", "b.jsonl", b"three\n");

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let (_, store, _) = open(&p);
    let runs = store.ingested_runs().unwrap();
    let first = store.log(runs[0].writer).unwrap();
    assert!(
        first.iter().all(|s| s.content.is_none()),
        "the aged lines went"
    );
    let second = store.log(runs[1].writer).unwrap();
    assert!(
        second.iter().all(|s| s.content.is_some()),
        "the new line is kept"
    );
    let entry = audited(&p).into_iter().find(|e| e.kind == "purge").unwrap();
    assert_eq!(entry.counter.as_deref(), Some("retention_purged"));
    assert!(
        entry.detail.ends_with(
            "(retention) by retention policy retention_policy.*.unparsed, as the store's purge 1"
        ),
        "{}",
        entry.detail
    );
    assert_eq!(counted(&p, "retention_purged").len(), 1);
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

/// SEC-31, I6: a retention purge that cannot read a transcript leaves
/// its source a hash that confirms nothing, audited and counted once,
/// however many of the ingest's purges could not confirm theirs.
#[test]
fn a_retention_purge_of_a_transcript_that_is_gone_audits_each_source_it_could_not_confirm_once() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    let a = transcript_in(&p, "-w-a", "a.jsonl", b"one\ntwo\n");
    let b = transcript_in(&p, "-w-b", "b.jsonl", b"three\n");
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    p.now = NOW + 31 * DAY;
    std::fs::remove_file(a).unwrap();
    std::fs::remove_file(b).unwrap();

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(counted(&p, "retention_purged").len(), 2);
    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 2);
    let (_, store, _) = open(&p);
    assert!(
        store
            .sources()
            .unwrap()
            .iter()
            .all(|s| s.position.prefix == store::source::unconfirmable())
    );
    assert_eq!(store.unconfirmed().unwrap(), 0, "audited, so cleared");
}

#[test]
fn before_the_window_ends_and_with_no_policy_nothing_is_purged() {
    let mut p = Process::new();
    transcript_in(&p, "-w-a", "a.jsonl", b"one\n");
    p.manage(EVERY_ROOM);
    p.invoke(&["ingest", "--all"], &DEV);
    p.now = NOW + 30 * DAY;
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    let (_, store, _) = open(&p);
    assert!(
        store.log(store.ingested_runs().unwrap()[0].writer).unwrap()[0]
            .content
            .is_some()
    );
    drop(store);

    let none = Process::new();
    transcript_in(&none, "-w-a", "a.jsonl", b"one\n");
    none.invoke(&["ingest", "--all"], &DEV);
    let mut later = none;
    later.now = NOW + 900 * DAY;
    later.invoke(&["ingest", "--all"], &DEV);
    let (_, store, node) = open(&later);
    assert!(
        store.log(store.ingested_runs().unwrap()[0].writer).unwrap()[0]
            .content
            .is_some()
    );
    let marks = store
        .contents(node.device_writer(), record::event::EventKind::TimeMark)
        .unwrap();
    assert!(marks.is_empty(), "no policy, no mark");
}

struct Dry;

impl Entropy for Dry {
    fn fill<'b>(&mut self, _: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        Err(key::KeyError::Malformed("entropy".into()))
    }
}

/// A random source that fails after this many draws.
struct Draws(u32);

impl Entropy for Draws {
    fn fill<'b>(&mut self, out: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        if self.0 == 0 {
            return Dry.fill(out);
        }
        self.0 -= 1;
        OsEntropy.fill(out)
    }
}

#[test]
fn a_failure_to_apply_the_policies_is_audited_and_counted_and_stops_nothing() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    let (home, mut store, node) = open(&p);
    // A mark is due again.
    p.now = NOW + DAY;

    p.with_context(&DEV, |ctx| {
        let in_force = settings::in_force(ctx, &home, &[]);
        apply(
            ctx,
            &mut store,
            &node,
            &in_force.resolved.settings,
            &mut Dry,
            &mut Vec::new(),
        );
    });

    assert_eq!(counted(&p, "retention_failed").len(), 1);
}

/// ADM-07, SEC-31: whatever aged out goes in one purge. When a key for a
/// tombstone cannot be drawn nothing is purged, so nothing is said to
/// be; the next pass purges it all, audits each range and lists the
/// backups it left.
#[test]
fn a_purge_under_the_policies_goes_whole_or_not_at_all_and_lists_the_backups() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    transcript_in(&p, "-w-a", "a.jsonl", b"one\n");
    transcript_in(&p, "-w-b", "b.jsonl", b"two\n");
    p.invoke(&["ingest", "--all"], &DEV);
    back_up(&p);
    let (home, mut store, node) = open(&p);
    p.now = NOW + 31 * DAY;
    let mut applied_with = |entropy: &mut dyn Entropy| {
        let mut err = Vec::new();
        p.with_context(&DEV, |ctx| {
            let settings = settings::in_force(ctx, &home, &[]).resolved.settings;
            apply(ctx, &mut store, &node, &settings, entropy, &mut err);
        });

        String::from_utf8(err).unwrap()
    };

    // Enough for the time mark and the first range's tombstone, then for
    // both tombstones: the mark stands, and no range was purged alone.
    assert_eq!(applied_with(&mut Draws(2)), "");
    assert_eq!(counted(&p, "retention_failed").len(), 1);
    assert!(counted(&p, "retention_purged").is_empty());

    let err = applied_with(&mut Draws(2));
    assert_eq!(counted(&p, "retention_failed").len(), 1);
    assert_eq!(counted(&p, "retention_purged").len(), 2);
    assert!(err.contains("backups this purge did not erase"), "{err}");
}

/// SEC-31, I6: a purge that stands may have left a source it could not
/// confirm before the policies failed to apply.
#[test]
fn a_failure_to_apply_the_policies_still_audits_the_sources_a_purge_could_not_confirm() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    drop(crate::purge::tests::journalling(&p, "('unconfirmed', '1')"));
    let (home, mut store, node) = open(&p);
    p.now = NOW + DAY;

    p.with_context(&DEV, |ctx| {
        let in_force = settings::in_force(ctx, &home, &[]);
        apply(
            ctx,
            &mut store,
            &node,
            &in_force.resolved.settings,
            &mut Dry,
            &mut Vec::new(),
        );
    });

    assert_eq!(counted(&p, "retention_failed").len(), 1);
    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 1);
    assert_eq!(store.unconfirmed().unwrap(), 0, "audited, so cleared");
}

#[test]
fn a_range_the_purge_refuses_is_counted_and_never_erased() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    transcript_in(&p, "-w-a", "a.jsonl", b"one\n");
    p.invoke(&["ingest", "--all"], &DEV);
    let (home, mut store, node) = open(&p);
    let source = store.sources().unwrap().remove(0);
    let behind = store::Position {
        seen: source.position.offset + 10,
        ..source.position
    };
    store.advance(source.id, &behind).unwrap();
    p.now = NOW + 31 * DAY;

    p.with_context(&DEV, |ctx| {
        let in_force = settings::in_force(ctx, &home, &[]);
        apply(
            ctx,
            &mut store,
            &node,
            &in_force.resolved.settings,
            &mut OsEntropy,
            &mut Vec::new(),
        );
    });

    assert!(counted(&p, "purge_refused")[0].contains("pending ingest marker"));
    let writer = store.ingested_runs().unwrap()[0].writer;
    assert!(store.log(writer).unwrap()[0].content.is_some());
    assert!(Provenance::parse("unparsed").is_some());
}

#[test]
fn a_key_is_a_policy_only_when_it_names_a_room_a_class_and_a_window() {
    let days = Value::Integer(30);
    let id = RoomId::derive(&[1; 32], &[2; 16]).to_string();

    assert!(policy("retention_policy.*.web", &days).is_some());
    assert!(policy(&format!("retention_policy.{id}.web"), &days).is_some());
    for (name, value) in [
        ("recall.max_k", Value::Integer(30)),
        ("retention_policy.*.web", Value::Bool(true)),
        ("retention_policy.*.nonsense", Value::Integer(30)),
        ("retention_policy.not-a-room.web", Value::Integer(30)),
        ("retention_policy.*.web", Value::Integer(-1)),
    ] {
        assert!(policy(name, &value).is_none(), "{name}");
    }
}

#[test]
fn a_purge_whose_logs_were_held_open_is_audited_as_residue_too() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    transcript_in(&p, "-w-a", "a.jsonl", b"one\n");
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    p.now = NOW + 31 * DAY;
    let (home, _, _) = open(&p);
    let reader = rusqlite::Connection::open(home.store()).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    reader
        .query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
        .unwrap();

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "it stops no ingest");
    assert_eq!(counted(&p, "retention_purged").len(), 1);
    let [pending] = &counted(&p, "purge_unfinished")[..] else {
        panic!("one entry");
    };
    assert!(pending.contains("another connection held"), "{pending}");
    reader.execute_batch("COMMIT").unwrap();
}

/// SEC-31, I6: a purge whose last step fails has purged all the same, so
/// each range is audited under its policy, then the residue, and the
/// backups are listed.
#[test]
fn a_purge_whose_last_step_failed_audits_each_range_and_the_residue_and_lists_the_backups() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    let long = format!("{}\n", "x".repeat(9_000));
    transcript_in(&p, "-w-a", "a.jsonl", long.as_bytes());
    transcript_in(&p, "-w-b", "b.jsonl", b"two\n");
    p.invoke(&["ingest", "--all"], &DEV);
    back_up(&p);
    let first = open(&p).1.ingested_runs().unwrap()[0].writer;
    stuck(&p, first);
    p.now = NOW + 31 * DAY;

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!(code, EXIT_OK, "it stops no ingest: {err}");
    assert!(err.contains("backups this purge did not erase"), "{err}");
    assert_eq!(counted(&p, "retention_purged").len(), 2);
    let [pending, _pages] = &counted(&p, "purge_unfinished")[..] else {
        panic!("an entry for the payload and one for the free pages");
    };
    assert!(pending.contains("removing a payload file"), "{pending}");
    assert!(counted(&p, "retention_failed").is_empty(), "it was applied");
}

/// SEC-31, I6: an aged event the pass could not read may hold a copy it
/// cannot name.
#[test]
fn a_retention_purge_says_which_events_it_could_not_read_and_names_each_range_by_its_policy() {
    let p = Process::new();
    let (_dir, mut store) = no_events();
    let policies = ["web", "user"].map(|class| format!("retention_policy.*.{class}"));
    let done = Done {
        unread: 1,
        prompt_commitments: 2,
        ..done(vec![
            plan(1, Some(&policies[0]), false),
            plan(5, Some(&policies[1]), false),
        ])
    };

    let beside = Beside {
        prompt_commitments: 2,
        unreferenced: 0,
    };
    let owed = |_| erased::owed_by_policies(&done.plans, beside, &policies);
    store
        .purge_unless_overtaken(writer(), &[], &[], &[], None, &owed)
        .unwrap();

    p.with_context(&DEV, |ctx| audit_purged(ctx, &mut store, &done));

    let named = counted(&p, "retention_purged");
    let [web, user] = &policies;
    let (writer, number) = (writer(), "as the store's purge 1");
    assert_eq!(
        named,
        [
            format!("purge of {writer}:1-1 (retention) by retention policy {web}, {number}"),
            format!("purge of {writer}:5-5 (retention) by retention policy {user}, {number}"),
            format!(
                "purge of 2 prompt commitments (retention) by retention policy {web}, {user}, {number}"
            ),
        ]
    );
    assert_eq!(counted(&p, "purge_event_unread").len(), 1);
    assert!(counted(&p, "purge_unfinished").is_empty(), "it finished");
}

#[test]
fn a_store_that_would_not_open_is_audited_as_a_retention_failure() {
    let p = Process::new();
    let none = configuration::resolve::Settings::defaults();

    p.with_context(&DEV, |ctx| {
        apply_opened(
            ctx,
            Err("the store is gone".to_owned()),
            &none,
            &mut OsEntropy,
            &mut Vec::new(),
        );
    });

    assert_eq!(counted(&p, "retention_failed").len(), 1);
}

/// SEC-31: a prompt the harness never wrote to a transcript ages like any
/// other, and its commitment goes with its key.
#[test]
fn ingest_erases_an_aged_prompt_commitment_and_audits_the_policy_behind_it() {
    let mut p = Process::new();
    p.manage("[retention_policy.\"*\"]\nuser = 30\n");
    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "hello")
    });
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    assert!(counted(&p, "retention_purged").is_empty(), "it is young");
    back_up(&p);
    p.now = NOW + 31 * DAY;

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(open(&p).1.held_prompt_commitments().unwrap().is_empty());
    let policy = "retention_policy.*.user";
    assert_eq!(
        counted(&p, "retention_purged"),
        [format!(
            "purge of 1 prompt commitments (retention) by retention policy {policy}, as the store's purge 1"
        )]
    );
}

/// SEC-31, I6: a prompt commitment with no hook time never ages out, so
/// each time the policies apply it is counted.
#[test]
fn a_prompt_commitment_no_policy_can_date_is_audited_and_counted() {
    let p = Process::new();
    let (_dir, mut store) = no_events();
    let applied = |undated| Applied {
        undated,
        ..Applied::default()
    };

    p.with_context(&DEV, |ctx| audit(ctx, &mut store, &applied(0)));
    assert!(audited(&p).is_empty());
    p.with_context(&DEV, |ctx| audit(ctx, &mut store, &applied(2)));

    assert_eq!(
        counted(&p, "purge_refused"),
        [
            "2 events or prompt commitments kept: with no recorded time, no time window or retention policy dates them"
        ]
    );
    assert_eq!(audited(&p)[0].operation, "retention");
}

/// ADM-07, SEC-22, I6: an entry the audit log refuses stays owed, and
/// `parinn doctor` fails and names the purge, until the next ingest writes
/// it, once.
#[test]
fn a_retention_purge_the_audit_log_takes_no_entry_for_owes_it_to_the_next_ingest() {
    let mut p = Process::new();
    p.manage(EVERY_ROOM);
    transcript_in(&p, "-w-a", "a.jsonl", b"one\n");
    p.invoke(&["ingest", "--all"], &DEV);
    p.now = NOW + 31 * DAY;
    break_the_audit_log(&p);
    p.invoke(&["ingest", "--all"], &DEV);
    mend_the_audit_log(&p);
    assert!(counted(&p, "retention_purged").is_empty());

    let (code, out, err) = p.invoke(&["doctor", "--json"], &DEV);

    let shown: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(code, crate::EXIT_FAILURE);
    assert_eq!(
        shown["retention_purges_owed_audit_entry"],
        serde_json::json!([1])
    );
    assert!(err.contains("writes: purge 1"), "{err}");
    for _ in 0..2 {
        assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
        assert_eq!(counted(&p, "retention_purged").len(), 1);
    }
    let (_, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert!(
        out.contains("\"retention_purges_owed_audit_entry\":[]"),
        "{out}"
    );
}
