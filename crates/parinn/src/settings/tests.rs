use std::path::PathBuf;

use administration::act::{Class, Recorded};
use audit::entry::Occurrence;
use configuration::layer::parse;
use configuration::source::{MANAGED_POLICY, OsUser};
use record::id::Seq;
use serde_json::json;

use super::*;
use crate::tests::unread_acts::lose_payloads;
use crate::tests::{DEV, Process, audited, junk_store, store_sql};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

fn accept(settings: serde_json::Value) -> Recorded {
    Recorded {
        writer: record::id::WriterId::derive(&[0; 32]),
        seq: Seq::FIRST,
        name: "configuration_accept".to_owned(),
        class: Class::Widening,
        content: json!({"act": "configuration_accept", "settings": settings}),
    }
}

/// The details of every audit entry naming `counter`.
fn details(p: &Process, counter: &str) -> Vec<String> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| e.detail)
        .collect()
}

#[test]
fn accepted_reads_the_settings_the_last_acceptance_recorded() {
    assert!(accepted(&[]).is_empty());
    let acts = [accept(json!({
        "recall.max_k": 10,
        "nonsense.key": 1,
        "flag.enabled": {"not": "a value"},
    }))];
    let got = accepted(&acts);
    assert_eq!(got.len(), 1);
    assert_eq!(
        got.get(&key("recall.max_k").unwrap()),
        Some(&Value::Integer(10))
    );
}

#[test]
fn recorded_keeps_every_key_but_a_trust_policy_one() {
    let layer = parse("recall.max_k = 10\ntrust_policy.web = 'trusted'\n").unwrap();
    assert_eq!(recorded(&layer), json!({"recall.max_k": 10}));
}

#[test]
fn managed_policy_is_the_documented_path_unless_a_development_build_overrides_it() {
    assert_eq!(managed_policy(None), PathBuf::from(MANAGED_POLICY));
    assert_eq!(
        managed_policy(Some("".into())),
        PathBuf::from(MANAGED_POLICY)
    );
    assert_eq!(
        managed_policy(Some("/tmp/p.toml".into())),
        PathBuf::from("/tmp/p.toml")
    );
}

#[test]
fn the_harness_managed_settings_are_the_documented_path_unless_a_development_build_overrides_it() {
    let documented = harness_managed(None);
    assert!(documented.ends_with("managed-settings.json"));
    assert!(documented.is_absolute());
    assert_eq!(harness_managed(Some("".into())), documented);
    assert_eq!(
        harness_managed(Some("/tmp/m.json".into())),
        PathBuf::from("/tmp/m.json")
    );
}

#[test]
fn every_failed_layer_and_ignored_key_has_its_occurrence() {
    let p = Process::new();
    p.configure("recal.max_k = 1\n");
    p.repository("node.deployment_mode = 'interactive'\ntrust_policy.web = 'trusted'\n");
    p.manage("trust_policy.\"tool_result:Bash\" = 'trusted'\nnonsense = 1\n");
    let mut q = Process::new();
    q.manage("trust_policy.\"mcp:github\" = 'trusted'\n");
    q.configure("trust_policy.file = 'trusted'\n");
    q.os_user = OsUser::Known(u32::MAX);

    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    q.invoke(&["ingest", "--path", &q.transcript("a\n")], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("parinn ingest: configuration "), "{err}");
    assert!(
        err.contains("parinn ingest: recording without managed policy "),
        "{err}"
    );
    assert_eq!(
        details(&p, "settings_layer_invalid"),
        ["configuration failed"]
    );
    assert_eq!(details(&p, "managed_policy_invalid").len(), 1);
    assert_eq!(
        details(&p, "repository_configuration_key_ignored"),
        ["repository configuration attempted to loosen node.deployment_mode"]
    );
    assert_eq!(
        details(&p, "trust_policy_key_ignored"),
        ["repository configuration: rejected trust override for web"]
    );
    assert_eq!(
        details(&q, "trust_policy_key_ignored"),
        [
            "configuration: rejected trust override for file",
            "managed policy: rejected trust override for mcp:github",
        ]
    );
}

#[test]
fn an_invalid_repository_configuration_has_its_own_detail() {
    let p = Process::new();
    p.repository("recall.max_k = 'ten'\n");
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    assert_eq!(
        details(&p, "settings_layer_invalid"),
        ["repository configuration failed"]
    );
    let (code, _, err) = p.invoke(&["status"], &DEV);
    assert_eq!(code, EXIT_USAGE);
    assert!(
        err.ends_with(".parinn.toml: key \"recall.max_k\": type error: want an integer\n"),
        "{err}"
    );
}

#[test]
fn occurrences_name_the_operation() {
    let p = Process::new();
    p.repository("recall.max_k = 99\n");
    let home = p_home(&p);
    let f = in_force(&ctx_of(&p), &home, &[]);
    let all = occurrences("hook UserPromptSubmit", &f);
    assert!(matches!(
        all.as_slice(),
        [Occurrence::Keyed {
            operation: "hook UserPromptSubmit",
            key: "recall.max_k",
            ..
        }]
    ));
}

#[test]
fn ingest_says_what_it_cannot_read_or_audit_and_still_records() {
    let p = Process::new();
    p.repository("recall.max_k = 99\n");
    let (code, _, _) = p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    assert_eq!(code, EXIT_OK);
    // The device key gone, the accepted configuration cannot be read.
    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();
    // An audit log that takes no entry.
    let audit_dir = p.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit_dir).unwrap();
    std::fs::write(&audit_dir, "").unwrap();
    crate::tests::set_mode(&audit_dir, 0o600);

    let (_, _, err) = p.invoke(&["ingest", "--path", &p.transcript("b\n")], &DEV);

    assert!(
        err.contains("parinn ingest: read the accepted configuration: "),
        "{err}"
    );
    assert!(err.contains("parinn ingest: audit the settings: "), "{err}");
}

#[test]
fn sources_find_the_repository_configuration_from_the_working_directory() {
    let p = Process::new();
    let home = p_home(&p);
    let ctx = ctx_of(&p);
    let s = sources(&ctx, &home);
    assert_eq!(s.configuration, p.parinn_home().join("config.toml"));
    assert_eq!(s.repository, None);
    assert_eq!(s.running, OsUser::Known(u32::MAX));
    p.repository("");
    assert_eq!(
        sources(&ctx, &home).repository,
        Some(p.dir.path().join(".parinn.toml"))
    );
}

fn p_home(p: &Process) -> Home {
    Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap()
}

/// A context for `p`'s directory, as `Process::invoke` makes one.
pub(crate) fn ctx_of(p: &Process) -> Context<'static> {
    let input: &'static dyn Fn() -> std::sync::mpsc::Receiver<std::io::Result<String>> =
        Box::leak(Box::new(|| std::sync::mpsc::channel().1));
    Context {
        build: &DEV,
        parinn_home: Some(p.parinn_home().into_os_string()),
        home: None,
        home_id: None,
        hook_panics: false,
        hook_hangs: false,
        terminal: true,
        working_dir: Some(p.dir.path().to_path_buf()),
        managed_policy: p.dir.path().join("managed").join("managed_policy.toml"),
        harness_managed: std::path::PathBuf::from("/nonexistent/managed-settings.json"),
        search_path: None,
        executable: None,
        node_identity: None,
        os_user: OsUser::Known(u32::MAX),
        input,
        clock: &|| 0,
        attended: false,
        hook_budget: None,
        write_margin: None,
        ancestry: || None,
        live_limit: None,
        query_deadline: None,
        user_git_config: None,
    }
}

#[test]
fn recorded_acts_are_none_while_the_first_start_is_unfinished() {
    let p = Process::new();
    let home = p_home(&p);
    home.create().unwrap();
    drop(Store::open(&home.store()).unwrap());
    assert_eq!(recorded_acts(&home), Ok(Vec::new()));
    assert_eq!(p.invoke(&["status"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_OK);

    // The genesis recorded, its device key not yet placed.
    let q = Process::new();
    q.invoke(&["ingest", "--path", &q.transcript("a\n")], &DEV);
    std::fs::remove_file(q.parinn_home().join("keys/device.key")).unwrap();
    std::fs::write(p_home(&q).staged(), "change").unwrap();
    assert_eq!(recorded_acts(&p_home(&q)), Ok(Vec::new()));
}

#[test]
fn recorded_acts_reports_a_store_whose_node_is_gone() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();
    assert!(recorded_acts(&p_home(&p)).is_err());
    let (code, _, err) = p.invoke(&["status"], &DEV);
    assert_eq!(code, crate::EXIT_FAILURE);
    assert!(err.starts_with("parinn status: "), "{err}");
    let (code, _, _) = p.invoke(&["doctor"], &DEV);
    assert_eq!(code, crate::EXIT_FAILURE);
}

/// How many acts [`acts_in`] reads in `p`'s home, none when it cannot,
/// and whether capture is on by them.
fn capture_of(p: &Process) -> (Option<usize>, Result<bool, String>) {
    let home = p_home(p);
    let store = Store::open(&home.store()).unwrap();
    let read = acts_in(&home, &store);
    let on = capture_is_on_by(&read, &home, &store);

    (read.ok().map(|acts| acts.len()), on)
}

/// ADM-02: the act `parinn uninstall` records turns capture off, also
/// once it removed the device key, without which the acts do not read.
#[test]
fn capture_is_off_once_uninstall_turned_it_off_with_the_device_key_or_without() {
    for (args, read) in [
        (&["uninstall"][..], Some(1)),
        (&["uninstall", "--remove", "device-key"], None),
    ] {
        let p = Process::new();
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_OK, "{err}");

        assert_eq!(capture_of(&p), (read, Ok(false)), "{args:?}");
    }
}

/// No act turned it off: capture is on before the node's first start
/// finished, after it, and once its device key is gone.
#[test]
fn capture_is_on_while_no_act_turned_it_off_with_the_device_key_or_without() {
    let p = Process::new();
    let home = p_home(&p);
    home.create().unwrap();
    drop(Store::open(&home.store()).unwrap());
    assert_eq!(capture_of(&p), (Some(0), Ok(true)));

    p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(capture_of(&p), (Some(1), Ok(true)));

    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();
    assert_eq!(capture_of(&p), (None, Ok(true)));
}

/// ADM-06: where an act's content is lost, the device seat of the node's
/// device key still says whether capture is on, and one a node identity
/// change replaced has no say until that key is gone too.
#[test]
fn an_older_device_seat_has_no_say_in_whether_capture_is_on_while_the_device_key_is_there() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    p.invoke(&["uninstall"], &DEV);
    std::fs::write(&id, "second").unwrap();
    let reason = "x".repeat(9000);
    let add = ["quarantine", "add", "--run", "r", "--reason", &reason];
    assert_eq!(p.invoke(&add, &DEV).0, EXIT_OK);
    lose_payloads(&p);

    assert_eq!(capture_of(&p), (None, Ok(true)));

    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();
    assert_eq!(capture_of(&p), (None, Ok(false)));
}

/// Without the device key no device seat turns capture on that another
/// last turned off, whichever of the two the store gives first.
#[test]
fn without_the_device_key_no_device_seat_turns_on_what_another_turned_off() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    p.node_identity = Some(id.clone());
    for (identity, act) in [
        ("first", &["uninstall"][..]),
        ("second", &["counter", "ack"]),
    ] {
        std::fs::write(&id, identity).unwrap();
        assert_eq!(p.invoke(act, &DEV).0, EXIT_OK, "{act:?}");
    }
    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();
    assert_eq!(capture_of(&p), (None, Ok(false)));

    // Each of the two seats now holds the act the other one did.
    store_sql(
        &p,
        "UPDATE events SET content = CASE WHEN content LIKE '%capture_off%'
             THEN replace(content, 'capture_off', 'counter_ack')
             ELSE replace(content, 'counter_ack', 'capture_off') END
         WHERE kind = 'principal_act'",
    );
    assert_eq!(capture_of(&p), (None, Ok(false)));
}

/// Statements that each leave a store open, but its device seat's acts
/// unread: no seat's row reads, no certificate does, or no act does.
pub(crate) const UNREADABLE_ACTS: [&str; 3] = [
    "UPDATE seats SET certificate = '{'",
    "UPDATE seats SET certificate = '{}'",
    "UPDATE events SET content = CAST(x'ff' AS TEXT) WHERE kind = 'principal_act'",
];

/// I6: a device seat whose acts do not read may have turned capture off,
/// so whether it is on is an error to say, never on.
#[test]
fn whether_capture_is_on_is_an_error_where_a_device_seat_s_acts_do_not_read() {
    for uninstall in [&["uninstall"][..], &["uninstall", "--remove", "device-key"]] {
        for unreadable in UNREADABLE_ACTS {
            let p = Process::new();
            p.invoke(uninstall, &DEV);
            assert_eq!(capture_of(&p).1, Ok(false));
            store_sql(&p, unreadable);

            let (_, read) = capture_of(&p);
            let in_home = capture_is_on_in_home(&ctx_of(&p));

            assert!(read.is_err(), "{uninstall:?}, {unreadable}: {read:?}");
            assert_eq!(in_home, read, "{uninstall:?}, {unreadable}");
        }
    }
}

/// I6: a hook handler, an MCP server and an install count under one counter
/// that it does not read, each under its own operation.
#[test]
fn a_failure_to_read_whether_capture_is_on_is_counted_under_its_operation() {
    assert_eq!(
        capture_unread("install"),
        Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::CaptureUnread,
            operation: "install",
            detail: "whether capture is on could not be read",
        }
    );
}

/// Before there is a store, or a schema in it, no act turned capture off.
#[test]
fn capture_is_on_in_a_home_that_holds_no_store_yet() {
    let p = Process::new();
    assert_eq!(capture_is_on_in_home(&ctx_of(&p)), Ok(true), "no home");
    let home = p_home(&p);
    home.create().unwrap();
    assert_eq!(capture_is_on_in_home(&ctx_of(&p)), Ok(true), "no store");

    std::fs::write(home.store(), "").unwrap();
    crate::tests::set_mode(&home.store(), 0o600);

    assert_eq!(capture_is_on_in_home(&ctx_of(&p)), Ok(true), "no schema");
}

#[test]
fn whether_capture_is_on_is_an_error_where_the_store_or_the_home_is_refused() {
    let p = Process::new();
    p_home(&p).create().unwrap();
    junk_store(&p);

    let no_store = "the store: file is not a database";
    assert_eq!(capture_is_on_in_home(&ctx_of(&p)), Err(no_store.to_owned()));

    // Bound to a home id this process is not given (SEC-03).
    let binding = p.parinn_home().join("home.json");
    std::fs::write(&binding, r#"{"id":"home-a"}"#).unwrap();
    crate::tests::set_mode(&binding, 0o600);

    let no_home = "the home is bound to a home id, and PARINN_HOME_ID supplies none";
    assert_eq!(capture_is_on_in_home(&ctx_of(&p)), Err(no_home.to_owned()));
}
