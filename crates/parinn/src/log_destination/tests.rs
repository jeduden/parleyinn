use std::ffi::OsString;

use super::{carried, command_structured_log, set_to_stderr};
use crate::LogSettings;
use crate::tests::{DEV, NOW, Process, logged_lines, set_mode};
use administration::home::Home;

/// A process whose home exists, and the settings layers its commands
/// read.
fn homed() -> (Process, Home, LogSettings) {
    let p = Process::new();
    p.configure("recall.max_k = 10\n");
    let ctx = crate::settings::tests::ctx_of(&p);
    let settings = LogSettings {
        managed: ctx.managed_policy.clone(),
        os_user: ctx.os_user,
    };
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    (p, home, settings)
}

/// Logs one event through the log `command` gets in `p`'s home.
fn log_as(p: &Process, settings: LogSettings, command: &str) {
    let log = command_structured_log(
        Some(command),
        None,
        Some(OsString::from(p.dir.path())),
        None,
        settings,
        || NOW,
    );
    tracing::dispatcher::with_default(&tracing::Dispatch::new(log), || {
        tracing::info!("logged");
    });
}

#[test]
fn the_setting_names_stderr_and_managed_policy_overrides_the_configuration() {
    let (p, home, settings) = homed();
    assert!(!set_to_stderr(&home, &settings));
    p.configure("structured_log.destination = 'stderr'\n");
    assert!(set_to_stderr(&home, &settings));
    p.manage("structured_log.destination = 'file'\n");
    assert!(!set_to_stderr(&home, &settings));
}

#[test]
fn a_repository_configuration_never_moves_the_log() {
    let (p, home, settings) = homed();
    p.repository("structured_log.destination = 'stderr'\n");
    assert!(!set_to_stderr(&home, &settings));
}

#[test]
fn a_hook_handler_logs_to_the_log_file_whatever_the_setting() {
    let (p, _, settings) = homed();
    p.configure("structured_log.destination = 'stderr'\n");
    set_mode(&p.parinn_home(), 0o700);

    log_as(&p, settings.clone(), "status");
    assert!(logged_lines(&p).is_empty(), "the command logs to stderr");

    log_as(&p, settings, "hook");
    assert_eq!(logged_lines(&p).len(), 1);
}

/// The handler's work runs on a thread of its own, where its failure
/// still reaches the log.
#[test]
fn a_hook_handlers_failure_is_logged_from_its_job_thread() {
    let mut p = Process::new();
    let file = p.dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    let input = crate::hook_handlers::tests::session_start(&p, "s1", "startup");
    let mut input: serde_json::Value = serde_json::from_str(&input).unwrap();
    input["transcript_path"] = serde_json::json!(file.join("below.jsonl"));
    p.lines = vec![input.to_string()];

    crate::tests::log_with(&p, None, || {
        assert_eq!(p.invoke(&["hook", "SessionStart"], &DEV).0, 0);
    });

    let logged = logged_lines(&p);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0]["msg"], "hook failed");
    assert_eq!(logged[0]["fields"]["operation"], "hook SessionStart");
    assert_eq!(
        logged[0]["fields"]["detail"],
        "transcript path could not be read"
    );
}

#[test]
fn carried_work_logs_where_the_thread_that_handed_it_on_does() {
    let (p, ..) = homed();
    crate::tests::log_with(&p, None, || {
        let (done, wait) = std::sync::mpsc::channel();
        let work = carried(move || {
            tracing::info!("from a thread");
            done.send(()).unwrap();
        });
        std::thread::spawn(work);
        wait.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
    });

    assert_eq!(logged_lines(&p)[0]["msg"], "from a thread");
}

/// `tracing` keeps the answer it got when a callsite was first reached,
/// and the thread that reaches it first may be another test's.
#[test]
fn a_log_has_the_line_of_a_callsite_a_thread_without_a_log_reached_first() {
    let (p, ..) = homed();
    let say = || tracing::info!("reached twice");
    crate::tests::log_with(&p, None, || {
        std::thread::scope(|threads| {
            threads.spawn(say);
        });
        say();
    });

    let logged = logged_lines(&p);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0]["msg"], "reached twice");
}
