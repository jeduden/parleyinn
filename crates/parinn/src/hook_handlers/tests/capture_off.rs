//! While capture is off a hook handler holds nothing of what it was given
//! and still answers its restore block (ADM-02).

use administration::act::{Act, record};
use administration::node::Node;

use super::*;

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
    record(&mut store, &node, &Act::CaptureOn, &mut OsEntropy).unwrap();
    drop(store);

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    let held = held(&p);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].observation.harness_session, "s1");
}
