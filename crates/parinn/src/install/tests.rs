use serde_json::json;

use super::*;
use crate::EXIT_OK;
use crate::tests::{DEV, Process};

/// What install says while capture is off.
const OFF: &str = "capture: off, so this node's hook handlers and MCP servers record none of its \
                   runs' events (parinn capture on turns it on)\n";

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
        search_path: None,
        executable: None,
        node_identity: None,
        os_user: configuration::source::OsUser::Known(u32::MAX),
        input: &input,
        clock: &|| NOW,
        attended: false,
        hook_budget: Some(LENIENT),
        write_margin: None,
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
    let once = with_hooks(json!({})).unwrap();

    assert_eq!(with_hooks(once.clone()).unwrap(), once);
}

#[test]
fn the_tool_hooks_match_bash_alone_and_the_others_match_every_call() {
    let settings = with_hooks(json!({})).unwrap();

    for hook in HOOKS {
        let matcher = &settings["hooks"][hook.name()][0]["matcher"];
        let tool = matches!(
            hook,
            Hook::PreToolUse | Hook::PostToolUse | Hook::PostToolUseFailure
        );
        assert_eq!(matcher == "Bash", tool, "{hook:?}");
        assert_eq!(matcher.is_null(), !tool, "{hook:?}");
    }
}

#[test]
fn a_server_registered_already_is_left_as_it_is() {
    let theirs = json!({"mcpServers": {"parinn": {"command": "other"}}});

    assert_eq!(with_server(theirs.clone()).unwrap(), theirs);
}

#[test]
fn a_hooks_value_that_is_no_object_or_list_is_refused_not_replaced_or_panicked_on() {
    for bad in [
        json!({"hooks": 3}),
        json!({"hooks": []}),
        json!({"hooks": {"SessionStart": 3}}),
    ] {
        assert!(with_hooks(bad).is_err());
    }
    for bad in [json!({"mcpServers": []}), json!({"mcpServers": 3})] {
        assert!(with_server(bad).is_err());
    }
}

#[test]
fn an_install_over_a_malformed_value_is_refused_counted_and_leaves_the_file() {
    let p = Process::new();
    std::fs::write(config(&p), r#"{"mcpServers": []}"#).unwrap();

    let (code, _, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("mcpServers is not an object"), "{err}");
    assert_eq!(
        std::fs::read_to_string(config(&p)).unwrap(),
        r#"{"mcpServers": []}"#
    );
}

#[test]
fn the_diff_shows_every_removed_and_added_line_and_none_it_left_unchanged() {
    let lines = line_diff("a\nb\nc\nd", "a\nx\nc\nd\ne");

    assert_eq!(lines, ["- b", "+ x", "+ e"]);
    assert!(line_diff("a\nb", "a\nb").is_empty());
    assert_eq!(line_diff("", "a"), ["+ a"]);
    assert_eq!(line_diff("a", ""), ["- a"]);
}

#[test]
fn a_span_too_large_to_compare_is_shown_whole_as_removed_and_added() {
    let old: String = (0..2100).map(|i| format!("o{i}\n")).collect();
    let new: String = (0..2100).map(|i| format!("n{i}\n")).collect();

    let lines = line_diff(&old, &new);

    assert_eq!(lines.len(), 2101);
    assert_eq!(lines[0], "- (2100 lines)");
    assert!(lines[2100].starts_with("+ "));
    assert!(
        !lines.join("\n").contains("o17"),
        "no removed value is printed"
    );
}

#[test]
fn a_file_written_another_way_is_said_to_be_rewritten_and_shows_only_what_it_gains() {
    let p = Process::new();
    std::fs::write(config(&p), r#"{"b": "keep-me-secret",   "a": 2}"#).unwrap();

    let (_, out, _) = p.invoke(&["install"], &DEV);

    assert!(out.contains("# rewritten with sorted keys"), "{out}");
    assert!(out.contains("+     \"parinn\": {"), "{out}");
    assert!(
        !out.contains("keep-me-secret"),
        "no unchanged value is printed: {out}"
    );
    assert!(
        out.lines().all(|l| !l.starts_with("- ") || l == "- {}"),
        "{out}"
    );
}

#[test]
fn a_file_written_the_way_install_writes_it_is_not_said_to_be_rewritten() {
    let p = Process::new();
    p.invoke(&["install", "--yes"], &DEV);
    std::fs::write(config(&p), "{\n  \"a\": 2\n}\n").unwrap();

    let (_, out, _) = p.invoke(&["install"], &DEV);

    assert!(!out.contains("# rewritten"), "{out}");
}

#[test]
fn a_settings_file_that_cannot_be_written_is_refused_unwritten() {
    let p = Process::new();
    std::os::unix::fs::symlink("/nonexistent/dir/target", config(&p)).unwrap();

    let (code, _, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("refused"), "{err}");
    assert!(err.contains("already written"), "{err}");
    assert!(err.contains("settings.json"), "{err}");
    assert!(settings(&p).exists(), "the first file was written");
}

#[test]
fn managed_settings_behind_a_path_that_cannot_be_checked_count_as_in_force() {
    let p = Process::new();
    // A file where a directory is wanted: the check fails, never "absent".
    std::fs::write(p.dir.path().join("harness"), "a file").unwrap();

    let (code, _, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("managed settings are in force"), "{err}");
    assert!(!settings(&p).exists());
}

#[test]
fn an_install_over_the_principal_s_own_hooks_appends_and_keeps_them() {
    let p = Process::new();
    std::fs::create_dir_all(p.dir.path().join(".claude")).unwrap();
    let theirs =
        json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "mine"}]}]}});
    std::fs::write(settings(&p), format!("{theirs:#}")).unwrap();

    let (code, out, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.lines().all(|l| !l.starts_with("- ") || l == "- {}"),
        "no line of theirs is removed: {out}"
    );
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(settings(&p)).unwrap()).unwrap();
    let entries = written["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["hooks"][0]["command"], "mine");
}

#[test]
fn a_refusal_is_audited_and_counted_under_its_own_counter() {
    let p = Process::new();
    p.invoke(&["install"], &DEV);

    let counters: Vec<Option<String>> = audit::log::Log::new(p.parinn_home().join("audit"))
        .entries()
        .unwrap()
        .into_iter()
        .map(|e| e.counter)
        .collect();

    assert!(
        counters.contains(&Some("install_refused".to_owned())),
        "{counters:?}"
    );
}

fn counters(p: &Process) -> Vec<String> {
    audit::log::Log::new(p.parinn_home().join("audit"))
        .entries()
        .unwrap()
        .into_iter()
        .filter_map(|e| e.counter)
        .collect()
}

fn installed() -> Process {
    let p = Process::new();
    std::fs::create_dir_all(p.dir.path().join(".claude")).unwrap();
    std::fs::write(settings(&p), "{\"theme\": \"dark\"}\n").unwrap();
    p.invoke(&["install", "--yes"], &DEV);
    p
}

#[test]
fn an_uninstall_removes_the_registrations_and_keeps_the_principal_s_own_entries() {
    let p = installed();

    let (code, out, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let left: Value =
        serde_json::from_str(&std::fs::read_to_string(settings(&p)).unwrap()).unwrap();
    assert_eq!(left, json!({"theme": "dark"}));
    let server: Value =
        serde_json::from_str(&std::fs::read_to_string(config(&p)).unwrap()).unwrap();
    assert_eq!(server, json!({}));
    assert!(out.contains("removed"), "{out}");
    assert!(
        out.contains("only parinn purge removes its content"),
        "{out}"
    );
}

/// ADM-02: installing does not turn capture on, so it says that capture is
/// off, also where uninstall took the device key, without which the node's
/// acts do not read.
#[test]
fn an_install_says_while_capture_is_off_that_nothing_is_recorded() {
    for uninstall in [&["uninstall"][..], &["uninstall", "--remove", "device-key"]] {
        let p = installed();
        assert_eq!(p.invoke(uninstall, &DEV).0, EXIT_OK);

        let (_, declined, _) = p.invoke(&["install"], &DEV);
        let (_, applied, _) = p.invoke(&["install", "--yes"], &DEV);
        let again = p.invoke(&["install", "--yes"], &DEV);

        assert!(!declined.contains("capture"), "{declined}");
        assert!(
            applied.ends_with(&format!("\ninstalled\n{OFF}")),
            "{applied}"
        );
        assert_eq!(
            again,
            (EXIT_OK, format!("already installed\n{OFF}"), String::new())
        );
    }
}

#[test]
fn an_install_says_nothing_of_capture_while_it_is_on() {
    let p = installed();
    p.invoke(&["uninstall"], &DEV);
    p.invoke(&["capture", "on"], &DEV);

    let (_, applied, _) = p.invoke(&["install", "--yes"], &DEV);
    let (_, again, _) = p.invoke(&["install", "--yes"], &DEV);

    assert!(applied.ends_with("installed\n"), "{applied}");
    assert_eq!(again, "already installed\n");
}

#[test]
fn an_uninstall_lists_each_artifact_offers_its_removal_and_audits_each_left() {
    let p = installed();

    let (_, out, _) = p.invoke(&["uninstall"], &DEV);

    assert!(
        out.contains("remove with: parinn uninstall --remove device-key"),
        "{out}"
    );
    assert!(counters(&p).contains(&"uninstall_left".to_owned()));
}

#[test]
fn an_uninstall_removes_what_is_named_except_what_is_kept() {
    let p = installed();
    let keys = p.parinn_home().join("keys");

    let (code, out, err) = p.invoke(
        &["uninstall", "--remove", "all", "--keep", "device-key"],
        &DEV,
    );

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(keys.join("device.key").exists());
    assert!(out.contains("artifact device-key: "), "{out}");
    assert!(!out.contains("artifact device-key: removed"), "{out}");
}

#[test]
fn an_uninstall_that_removes_an_artifact_by_name_removes_a_directory_and_says_so() {
    let p = installed();
    p.invoke(&["uninstall"], &DEV);
    let logs = p.parinn_home().join("logs");
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&logs)
        .unwrap();
    std::fs::write(logs.join("a.log"), "x").unwrap();
    std::fs::set_permissions(
        logs.join("a.log"),
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();

    let (code, out, err) = p.invoke(&["uninstall", "--remove", "logs"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(!logs.exists());
    assert!(out.contains("artifact logs: removed"), "{out}");
}

#[test]
fn an_uninstall_without_a_terminal_changes_nothing_and_points_to_the_plugin_removal() {
    let mut p = installed();
    p.terminal = false;
    let before = std::fs::read(settings(&p)).unwrap();

    let (code, _, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("plugin removal"), "{err}");
    assert_eq!(std::fs::read(settings(&p)).unwrap(), before);
}

#[test]
fn an_uninstall_the_gate_refuses_changes_nothing_and_points_to_the_plugin_removal() {
    let p = installed();
    p.manage("authenticator.required = true\n");
    let before = std::fs::read(settings(&p)).unwrap();

    let (code, _, err) = p.invoke(&["uninstall"], &DEV);

    assert_ne!(code, EXIT_OK, "{err}");
    assert!(err.contains("plugin removal"), "{err}");
    assert_eq!(std::fs::read(settings(&p)).unwrap(), before);
}

#[test]
fn an_uninstall_with_a_flag_it_does_not_know_is_a_usage_failure() {
    let p = installed();

    for args in [
        &["uninstall", "--bogus"][..],
        &["uninstall", "--scope", "project"],
        &["uninstall", "--remove", "nothing"],
        &["uninstall", "--keep"],
    ] {
        assert_eq!(p.invoke(args, &DEV).0, crate::EXIT_USAGE, "{args:?}");
    }
    assert_eq!(p.invoke(&["uninstall", "--scope", "user"], &DEV).0, EXIT_OK);
}

#[test]
fn an_uninstall_over_unreadable_settings_is_refused_unchanged() {
    let p = installed();
    std::fs::write(settings(&p), "[1]").unwrap();

    let (code, _, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert_eq!(std::fs::read_to_string(settings(&p)).unwrap(), "[1]");
}

#[test]
fn an_uninstall_without_a_home_is_refused() {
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
        search_path: None,
        executable: None,
        node_identity: None,
        os_user: configuration::source::OsUser::Known(u32::MAX),
        input: &input,
        clock: &|| NOW,
        attended: false,
        hook_budget: Some(LENIENT),
        write_margin: None,
        ancestry: own_harness,
        live_limit: None,
        query_deadline: None,
        user_git_config: None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = uninstall(std::iter::empty(), &ctx, &mut out, &mut err);

    assert_eq!(code, EXIT_FAILURE);
    assert!(String::from_utf8(err).unwrap().contains("no home"));
}

#[test]
fn only_registrations_install_wrote_are_taken_out() {
    let ours = hook_entry(HOOKS[0]);
    let theirs = json!({"hooks": [{"type": "command", "command": "mine"}]});
    let settings = json!({"hooks": {HOOKS[0].name(): [theirs.clone(), ours]}, "x": 1});

    let without = uninstall::without_hooks(settings).unwrap();

    assert_eq!(
        without,
        json!({"hooks": {HOOKS[0].name(): [theirs]}, "x": 1})
    );
    let other = json!({"mcpServers": {"parinn": {"command": "mine"}}});
    assert_eq!(uninstall::without_server(other.clone()).unwrap(), other);
}

#[test]
fn a_registration_that_is_no_object_is_left_as_it_is() {
    let hooks = json!({"hooks": 3});
    assert_eq!(uninstall::without_hooks(hooks.clone()).unwrap(), hooks);
    let servers = json!({"mcpServers": []});
    assert_eq!(uninstall::without_server(servers.clone()).unwrap(), servers);
}

#[test]
fn an_uninstall_over_a_home_other_users_can_enter_is_refused_unchanged() {
    let p = installed();
    std::fs::create_dir_all(p.parinn_home()).unwrap();
    let before = std::fs::read(settings(&p)).unwrap();

    let (code, _, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("owner-only"), "{err}");
    assert_eq!(std::fs::read(settings(&p)).unwrap(), before);
}
