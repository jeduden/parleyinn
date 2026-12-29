use serde_json::json;

use super::*;
use crate::EXIT_OK;
use crate::tests::{Closed, DEV, Process, audited, break_the_audit_log, recorded, store_sql};

/// What uninstall says before it changes anything.
const TURNING_OFF: &str = "turning capture off: this node's hook handlers and MCP servers will \
                           record none of its runs' events\n";

/// What uninstall reports, and install and status say, while capture is
/// off.
const OFF: &str = "capture: off, so this node's hook handlers and MCP servers record none of its \
                   runs' events (parinn capture on turns it on)\n";
/// The same once the home holds no device key.
const OFF_KEYLESS: &str = "capture: off, so this node's hook handlers and MCP servers record none \
                           of its runs' events (its device key is gone, so parinn capture on \
                           cannot turn it on)\n";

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
    for (uninstall, off) in [
        (&["uninstall"][..], OFF),
        (&["uninstall", "--remove", "device-key"], OFF_KEYLESS),
    ] {
        let p = installed();
        assert_eq!(p.invoke(uninstall, &DEV).0, EXIT_OK);

        let (_, declined, _) = p.invoke(&["install"], &DEV);
        let (_, applied, _) = p.invoke(&["install", "--yes"], &DEV);
        let again = p.invoke(&["install", "--yes"], &DEV);

        assert!(!declined.contains("capture"), "{declined}");
        assert!(
            applied.ends_with(&format!("\ninstalled\n{off}")),
            "{applied}"
        );
        assert_eq!(
            again,
            (EXIT_OK, format!("already installed\n{off}"), String::new())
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

/// I6: an uninstall may have turned capture off in a store that does not
/// read, so install says and counts that it does not know, and installs as
/// ever.
#[test]
fn an_install_says_and_counts_when_whether_capture_is_on_does_not_read() {
    let p = installed();
    p.invoke(&["uninstall"], &DEV);
    store_sql(&p, "UPDATE seats SET certificate = '{'");

    let (code, applied, err) = p.invoke(&["install", "--yes"], &DEV);
    let again = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_OK);
    assert!(applied.ends_with("\ninstalled\n"), "{applied}");
    let unread = "parinn install: whether capture is on could not be read: \
                  the store is corrupt: seat certificate\n";
    assert_eq!(err, unread);
    assert_eq!(
        again,
        (EXIT_OK, "already installed\n".to_owned(), unread.to_owned())
    );
    let counted: Vec<_> = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("capture_unread"))
        .map(|e| (e.operation, e.detail))
        .collect();
    let failure = ("install", "whether capture is on could not be read");
    let failure = (failure.0.to_owned(), failure.1.to_owned());
    assert_eq!(counted, [failure.clone(), failure]);
}

/// I6: what the audit log does not take either is said, and the install
/// stands.
#[test]
fn an_install_says_when_it_cannot_count_that_whether_capture_is_on_does_not_read() {
    let p = installed();
    p.invoke(&["uninstall"], &DEV);
    store_sql(&p, "UPDATE seats SET certificate = '{'");
    break_the_audit_log(&p);

    let (code, applied, err) = p.invoke(&["install", "--yes"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(applied.ends_with("\ninstalled\n"), "{applied}");
    let said = "parinn install: whether capture is on could not be read: \
                the store is corrupt: seat certificate; audit it: ";
    assert!(err.starts_with(said), "{err}");
}

/// What a home holds that uninstall changes: both settings files, and how
/// many principal acts the record holds, none before there is a store with
/// a schema.
fn state(p: &Process) -> (Vec<u8>, Vec<u8>, u32) {
    let store = p.parinn_home().join("store.db");
    let count = |sql: &str| -> u32 {
        let conn = rusqlite::Connection::open(&store).unwrap();
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    };
    let made =
        store.exists() && count("SELECT count(*) FROM sqlite_schema WHERE name = 'events'") == 1;
    let acts = if made {
        count("SELECT count(*) FROM events WHERE kind = 'principal_act'")
    } else {
        0
    };

    (
        std::fs::read(settings(p)).unwrap(),
        std::fs::read(config(p)).unwrap(),
        acts,
    )
}

/// A stdout that keeps what it is given, and with each write whether
/// uninstall had changed anything by then.
struct Watched<'p> {
    p: &'p Process,
    before: (Vec<u8>, Vec<u8>, u32),
    out: String,
    /// What had been shown when the first change was seen.
    unchanged_until: Option<String>,
}

impl Write for Watched<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.unchanged_until.is_none() && state(self.p) != self.before {
            self.unchanged_until = Some(self.out.clone());
        }
        self.out.push_str(&String::from_utf8_lossy(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs `args` with `stdout`: the exit code and what stderr took.
fn invoke_into(p: &Process, args: &[&str], stdout: &mut dyn Write) -> (u8, String) {
    let mut err = Vec::new();
    let code = p.with_context(&DEV, |ctx| {
        crate::run(args.iter().map(|a| (*a).to_owned()), ctx, stdout, &mut err)
    });

    (code, String::from_utf8(err).unwrap())
}

/// I7, ADM-02: the diff of each settings file, and that capture is turned
/// off, are out before the act is recorded and before either file changes.
#[test]
fn an_uninstall_shows_each_change_before_it_makes_any() {
    let p = installed();
    let mut stdout = Watched {
        before: state(&p),
        p: &p,
        out: String::new(),
        unchanged_until: None,
    };

    let (code, err) = invoke_into(&p, &["uninstall"], &mut stdout);

    assert_eq!(code, EXIT_OK, "{err}");
    let shown = stdout.unchanged_until.unwrap();
    for file in [settings(&p), config(&p)] {
        assert!(
            shown.contains(&format!("--- {}\n", file.display())),
            "{shown}"
        );
    }
    for removed in [
        "parinn hook SessionStart",
        "parinn hook SessionEnd",
        "mcpServers",
    ] {
        let line = |l: &str| l.starts_with("- ") && l.contains(removed);
        assert!(shown.lines().any(line), "{removed}: {shown}");
    }
    assert!(!shown.contains("dark"), "an unchanged value: {shown}");
    assert!(shown.ends_with(TURNING_OFF), "{shown}");
    let report = stdout.out.strip_prefix(&shown).unwrap();
    assert!(report.starts_with("registration "), "{report}");
    assert!(report.contains(&format!(": removed\n{OFF}")), "{report}");
}

/// A stdout that takes what it is given and cannot pass it on.
struct Unflushed;

impl Write for Unflushed {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("closed"))
    }
}

/// What stdout does not take was not shown, so nothing changes (I7).
#[test]
fn an_uninstall_that_cannot_show_its_changes_makes_none() {
    let refusing: [&mut dyn Write; 2] = [&mut Closed, &mut Unflushed];
    for stdout in refusing {
        let p = installed();
        let before = state(&p);

        let (code, err) = invoke_into(&p, &["uninstall", "--remove", "all"], stdout);

        assert_eq!(code, EXIT_FAILURE);
        assert!(err.contains("closed"), "{err}");
        assert_eq!(state(&p), before);
        assert!(p.parinn_home().join("keys/device.key").exists());
        assert!(recorded(&p).is_empty());
    }
}

/// A plugin or a managed install registers nothing uninstall can take out,
/// so there is no diff; capture is turned off all the same.
#[test]
fn an_uninstall_with_nothing_registered_shows_only_that_capture_is_turned_off() {
    let p = Process::new();

    let (code, out, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.starts_with(&format!("{TURNING_OFF}registration ")),
        "{out}"
    );
    assert!(out.contains(&format!(": none installed\n{OFF}")), "{out}");
    assert_eq!(recorded(&p)[0]["act"], "capture_off");
}

/// ADM-02: `parinn capture on` is the way back only while the home holds
/// the device key, so uninstall names it by what it leaves there.
#[test]
fn an_uninstall_names_the_way_back_only_where_it_leaves_the_device_key() {
    for (flags, off) in [
        (&["--remove", "device-key"][..], OFF_KEYLESS),
        (&["--remove", "all"], OFF_KEYLESS),
        (&["--remove", "all", "--keep", "device-key"], OFF),
        (&["--remove", "logs"], OFF),
    ] {
        let p = installed();

        let (code, out, err) = p.invoke(&[&["uninstall"], flags].concat(), &DEV);

        assert_eq!(code, EXIT_OK, "{flags:?}: {err}");
        let said = out.split_once(": removed\n").unwrap().1;
        assert!(
            said.contains(&format!("\n{off}artifact ")),
            "{flags:?}: {out}"
        );
        assert_eq!(out.matches("capture: off").count(), 1, "{flags:?}: {out}");
    }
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

    let (code, out, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    assert!(err.contains("plugin removal"), "{err}");
    assert_eq!(std::fs::read(settings(&p)).unwrap(), before);
}

#[test]
fn an_uninstall_the_gate_refuses_changes_nothing_and_points_to_the_plugin_removal() {
    let p = installed();
    p.manage("authenticator.required = true\n");
    let before = std::fs::read(settings(&p)).unwrap();

    let (code, out, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    assert!(err.contains("plugin removal"), "{err}");
    assert_eq!(std::fs::read(settings(&p)).unwrap(), before);
    assert!(recorded(&p).is_empty());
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

/// SEC-31: a purge knows a recall result by the name the harness gives the
/// server that returned it, so that name and the ones ParleyInn registers
/// its server under are the same.
#[test]
fn a_recall_result_comes_from_the_server_as_the_install_and_the_plugin_name_it() {
    let bundle = testkit::repo_root().join("plugin/bundle");
    let read = |file: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(bundle.join(file)).unwrap()).unwrap()
    };
    let server = |config: &Value| -> String {
        let servers = config["mcpServers"].as_object().unwrap();
        servers.keys().cloned().collect()
    };
    let installed = server(&with_server(json!({})).unwrap());
    let plugin = read(".claude-plugin/plugin.json")["name"].clone();
    let bundled = server(&read(".mcp.json"));

    let named = [
        installed,
        format!("plugin_{}_{bundled}", plugin.as_str().unwrap()),
    ];
    assert_eq!(record::recall_result::OWN_SERVER_NAMES, named.each_ref());
}
