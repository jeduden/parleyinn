use serde_json::json;

use super::*;
use crate::EXIT_OK;
use crate::tests::{DEV, Process};

fn settings(p: &Process) -> PathBuf {
    p.dir.path().join(".claude").join("settings.json")
}

fn config(p: &Process) -> PathBuf {
    p.dir.path().join(".claude.json")
}

#[test]
fn a_declined_install_shows_the_diff_and_writes_nothing() {
    let p = Process::new();

    let (code, out, err) = p.invoke(&["install", "--scope", "user"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(
        out.contains("\"command\": \"parinn hook SessionStart\""),
        "{out}"
    );
    assert!(err.contains("declined"), "{err}");
    assert!(!settings(&p).exists() && !config(&p).exists());
}

#[test]
fn an_install_with_yes_registers_every_hook_and_the_server_keeping_other_entries() {
    let p = Process::new();
    std::fs::create_dir_all(p.dir.path().join(".claude")).unwrap();
    std::fs::write(settings(&p), r#"{"theme": "dark"}"#).unwrap();

    let (code, out, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.ends_with("installed\n"), "{out}");
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(settings(&p)).unwrap()).unwrap();
    assert_eq!(written["theme"], "dark");
    for hook in HOOKS {
        let entries = written["hooks"][hook.name()].as_array().unwrap();
        assert!(registers(&entries[0], &hook_command(hook)), "{hook:?}");
    }
    assert_eq!(written["hooks"]["PostToolUse"][0]["matcher"], "Bash");
    let server: Value =
        serde_json::from_str(&std::fs::read_to_string(config(&p)).unwrap()).unwrap();
    assert_eq!(server["mcpServers"]["parinn"]["command"], "parinn");
}

#[test]
fn an_install_again_changes_nothing_and_says_so() {
    let p = Process::new();
    p.invoke(&["install", "--yes"], &DEV);
    let before = std::fs::read(settings(&p)).unwrap();

    let (code, out, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(out, "already installed\n");
    assert_eq!(std::fs::read(settings(&p)).unwrap(), before);
}

#[test]
fn the_registered_commands_spell_no_path_and_no_argument_but_a_name() {
    let p = Process::new();
    p.invoke(&["install", "--yes"], &DEV);

    let text = std::fs::read_to_string(settings(&p)).unwrap()
        + &std::fs::read_to_string(config(&p)).unwrap();

    assert!(
        !text.contains(&p.dir.path().display().to_string()),
        "{text}"
    );
    assert!(text.contains("\"command\": \"parinn hook SessionStart\""));
}

#[test]
fn the_harness_managed_settings_are_never_written_and_the_refusal_is_audited() {
    let p = Process::new();
    let managed = p.dir.path().join("harness").join("managed-settings.json");
    std::fs::create_dir_all(managed.parent().unwrap()).unwrap();
    std::fs::write(&managed, r#"{"hooks": {}}"#).unwrap();

    let (code, _, err) = p.invoke(&["install", "--scope", "user", "--yes"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("managed settings are in force"), "{err}");
    assert!(err.contains(MANAGED_PATH_DOC), "{err}");
    assert_eq!(
        std::fs::read_to_string(&managed).unwrap(),
        r#"{"hooks": {}}"#
    );
    assert!(!settings(&p).exists());
}

#[test]
fn a_settings_file_that_is_no_json_object_is_refused_unchanged() {
    for body in ["{", "[]"] {
        let p = Process::new();
        std::fs::create_dir_all(p.dir.path().join(".claude")).unwrap();
        std::fs::write(settings(&p), body).unwrap();

        let (code, _, err) = p.invoke(&["install", "--yes"], &DEV);

        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert_eq!(std::fs::read_to_string(settings(&p)).unwrap(), body);
    }
}

#[test]
fn a_settings_path_that_cannot_be_read_or_written_is_refused() {
    let p = Process::new();
    std::fs::create_dir_all(settings(&p)).unwrap();
    assert_eq!(p.invoke(&["install", "--yes"], &DEV).0, EXIT_FAILURE);

    let q = Process::new();
    std::fs::write(q.dir.path().join(".claude"), "a file").unwrap();
    assert_eq!(q.invoke(&["install", "--yes"], &DEV).0, EXIT_FAILURE);
}

#[test]
fn a_flag_it_does_not_know_is_a_usage_failure() {
    let p = Process::new();
    for args in [
        &["install", "--force"][..],
        &["install", "--scope", "project"],
        &["install", "--scope"],
    ] {
        assert_eq!(p.invoke(args, &DEV).0, EXIT_USAGE, "{args:?}");
    }
}

#[test]
fn an_install_without_a_home_is_refused() {
    use crate::tests::{LENIENT, NOW, own_harness};
    let p = Process::new();
    let input = || std::sync::mpsc::channel().1;
    let ctx = Context {
        build: &DEV,
        parinn_home: Some(p.parinn_home().into_os_string()),
        home: None,
        home_id: None,
        hook_panics: false,
        hook_hangs: false,
        terminal: true,
        working_dir: None,
        managed_policy: PathBuf::from("/nonexistent/managed_policy.toml"),
        harness_managed: PathBuf::from("/nonexistent/managed-settings.json"),
        node_identity: None,
        os_user: configuration::source::OsUser::Known(u32::MAX),
        input: &input,
        clock: &|| NOW,
        attended: false,
        hook_budget: Some(LENIENT),
        ancestry: own_harness,
        live_limit: None,
        query_deadline: None,
        user_git_config: None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = install(std::iter::empty(), &ctx, &mut out, &mut err);

    assert_eq!(code, EXIT_FAILURE);
    assert!(String::from_utf8(err).unwrap().contains("no home"));
}

#[test]
fn a_hook_already_registered_is_not_registered_twice() {
    let once = with_hooks(json!({}));

    assert_eq!(with_hooks(once.clone()), once);
    assert_eq!(
        with_hooks(json!({"hooks": {"SessionStart": 3}}))["hooks"]["SessionStart"][0]["hooks"][0]["command"],
        "parinn hook SessionStart"
    );
}

#[test]
fn a_server_registered_already_is_left_as_it_is() {
    let theirs = json!({"mcpServers": {"parinn": {"command": "other"}}});

    assert_eq!(with_server(theirs.clone()), theirs);
}

#[test]
fn a_settings_directory_that_cannot_be_made_is_refused_unwritten() {
    let p = Process::new();
    std::os::unix::fs::symlink("/nonexistent/target", p.dir.path().join(".claude")).unwrap();

    let (code, _, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("refused"), "{err}");
}
