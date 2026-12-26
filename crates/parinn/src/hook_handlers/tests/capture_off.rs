//! While capture is off a hook handler holds nothing of what it was given
//! and still answers its restore block (ADM-02).

use administration::act::{Act, record};
use administration::node::Node;

use super::*;
use crate::settings::tests::UNREADABLE_ACTS;
use crate::tests::unread_acts::{lose_payloads, with_a_large_act};
use crate::tests::{log_with, logged_lines, store_sql};

/// How `parinn uninstall` turns capture off: keeping the device key, and
/// removing it, after which the acts themselves no longer read.
const UNINSTALLS: [&[&str]; 2] = [&["uninstall"], &["uninstall", "--remove", "device-key"]];

/// Runs `args` at a terminal, which must pass.
#[track_caller]
fn at_terminal(p: &Process, args: &[&str]) {
    let (code, _, err) = p.invoke(args, &DEV);

    assert_eq!(code, EXIT_OK, "{args:?}: {err}");
}

/// What the home holds of hook inputs: each hook observation in the
/// store and each file held beside it, and each audit entry.
fn kept(p: &Process) -> (usize, usize, usize) {
    let beside = fs::read_dir(p.parinn_home().join("held-observations"))
        .map(Iterator::count)
        .unwrap_or_default();

    (held(p).len(), beside, entries(p).len())
}

#[test]
fn while_capture_is_off_a_hook_handler_holds_nothing_and_audits_nothing() {
    for uninstall in UNINSTALLS {
        let mut p = Process::new();
        tool_calls::bound_clone(&mut p, "0123456789");
        at_terminal(&p, uninstall);
        let before = kept(&p);

        for (name, input) in [
            ("SessionStart", session_start(&p, "s2", "startup")),
            (
                "UserPromptSubmit",
                user_prompt_submit(&p, "s1", "p1", "hello"),
            ),
            ("PreToolUse", tool_calls::planned_check("PreToolUse")),
            ("PostToolUse", tool_calls::planned_check("PostToolUse")),
            ("SessionEnd", session_end::session_end(&p, "s1")),
        ] {
            let ran = hook(&mut p, name, |_| input);

            assert_eq!(ran, (EXIT_OK, String::new(), String::new()), "{name}");
            assert_eq!(kept(&p), before, "{uninstall:?}: {name}");
            assert_eq!(markers(&p), Vec::<String>::new(), "{name}");
        }
        assert!(!stored(&p).contains("hello"));
    }
}

/// A hook input no handler records cannot drift from what it records, so
/// it adds no audit entry either.
#[test]
fn while_capture_is_off_a_drifting_hook_input_is_not_audited() {
    let mut p = Process::new();
    at_terminal(&p, &["uninstall"]);
    let before = entries(&p);

    hook(&mut p, "SessionStart", |p| {
        let mut input: Value = serde_json::from_str(&session_start(p, "s1", "startup")).unwrap();
        input["a_field_no_schema_names"] = json!(1);
        input.to_string()
    });

    assert_eq!(entries(&p), before);
}

/// I3: turning capture off stops what is recorded, never what restores.
#[test]
fn while_capture_is_off_a_restore_block_is_still_answered() {
    let mut p = pinned_with_on_prompt();
    at_terminal(&p, &["uninstall"]);

    let (_, start, _) = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "compact")
    });
    let (_, prompt, _) = hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "continue")
    });

    for out in [start, prompt] {
        assert!(out.contains("- [constraint] Stay."), "{out}");
    }
    assert_eq!(held(&p).len(), 0);
}

#[test]
fn once_capture_is_on_again_a_hook_handler_holds_what_it_observes() {
    let mut p = Process::new();
    at_terminal(&p, &["uninstall"]);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let mut store = store(&p);
    let node = Node::find(&home, &store).unwrap();
    record(&mut store, &node, &Act::CaptureOn, &[], &mut OsEntropy).unwrap();
    drop(store);

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    let held = held(&p);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].observation.harness_session, "s1");
}

/// I6: where the device seat's acts do not read, `parinn uninstall` may
/// have turned capture off, so a handler holds nothing, counts that it did
/// not, and goes on to its restore block, which reads those acts too.
#[test]
fn a_hook_handler_that_cannot_read_whether_capture_is_on_holds_nothing_and_counts_it() {
    for uninstall in UNINSTALLS {
        for unreadable in UNREADABLE_ACTS {
            let mut p = Process::new();
            at_terminal(&p, uninstall);
            store_sql(&p, unreadable);
            let before = entries(&p).len();

            let ran = hook(&mut p, "SessionStart", |p| {
                session_start(p, "s1", "compact")
            });

            let case = format!("{uninstall:?}, {unreadable}");
            assert_eq!(ran, (EXIT_OK, String::new(), String::new()), "{case}");
            assert_eq!(held(&p).len(), 0, "{case}");
            let audited = entries(&p).split_off(before);
            let counters: Vec<_> = audited.iter().filter_map(|(c, _)| c.as_deref()).collect();
            assert_eq!(
                counters,
                ["capture_unread", "restore_failed"],
                "{case}: {audited:?}"
            );
            let detail = audited[0].1.as_str();
            assert_eq!(detail, "whether capture is on could not be read", "{case}");
        }
    }
}

/// ENG-04: the audit entry says that it does not read, the log says why.
#[test]
fn a_hook_handler_logs_why_whether_capture_is_on_does_not_read() {
    let mut p = Process::new();
    at_terminal(&p, &["uninstall"]);
    store_sql(&p, UNREADABLE_ACTS[0]);
    p.lines = vec![session_start(&p, "s1", "startup")];

    log_with(&p, None, || {
        p.invoke(&["hook", "SessionStart"], &DEV);
    });

    let logged = logged_lines(&p);
    let said: Vec<_> = logged
        .iter()
        .filter(|line| line["msg"] == "read whether capture is on")
        .map(|line| &line["fields"]["error"])
        .collect();
    assert_eq!(
        said,
        ["the store is corrupt: seat certificate"],
        "{logged:?}"
    );
}

/// The acts of a home whose device key is gone do not read as its node's,
/// but its device seats' do: while none turned capture off it still holds,
/// and counts what it goes on without (I6, I9).
#[test]
fn without_its_device_key_a_home_holds_what_a_hook_handler_observes_while_capture_is_on() {
    let mut p = Process::new();
    // An ingest makes a run seat too, which has no say in it.
    at_terminal(&p, &["ingest", "--path", &p.transcript("a\n")]);
    fs::remove_file(p.parinn_home().join("keys").join("device.key")).unwrap();
    let before = entries(&p).len();

    let ran = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(held(&p).len(), 1);
    let failure = (Some("hook_failed".to_owned()), "acts not read".to_owned());
    assert_eq!(entries(&p).split_off(before), [failure]);
}

/// REC-09: the act that turned capture off lies in the log itself, so
/// the lost content of a large one does not hide it. The restore block
/// reads every act, so that it fails is counted all the same (I6).
#[test]
fn while_capture_is_off_a_hook_handler_holds_nothing_where_a_large_act_s_content_is_lost() {
    let mut p = with_a_large_act();
    at_terminal(&p, &["uninstall"]);
    lose_payloads(&p);
    let before = entries(&p).len();

    let ran = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(held(&p).len(), 0);
    let failure = (
        Some("restore_failed".to_owned()),
        "acts not read".to_owned(),
    );
    assert_eq!(entries(&p).split_off(before), [failure]);
}
