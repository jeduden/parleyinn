//! `parinn doctor` on the installed commands (ADM-17).

use std::os::unix::fs::PermissionsExt;

use super::*;

fn write(path: &Path, text: &str, mode: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A process whose installed executable is `bin/parinn` of its home,
/// which `PATH` names.
fn installed_process() -> (Process, PathBuf) {
    let mut p = Process::new();
    let core = p.dir.path().canonicalize().unwrap().join("bin/parinn");
    write(&core, "the core", 0o755);
    p.search_path = Some(core.parent().unwrap().as_os_str().to_owned());
    p.executable = Some(core.clone());
    (p, core)
}

fn register(p: &Process, file: &str, value: &Value) -> PathBuf {
    let path = p.dir.path().join(file);
    write(&path, &value.to_string(), 0o600);
    path
}

fn hook(command: &str) -> Value {
    json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": command}]}]}})
}

#[test]
fn doctor_reports_the_executable_each_installed_command_resolves_to() {
    let (p, core) = installed_process();
    assert_eq!(p.invoke(&["install", "--yes"], &DEV).0, EXIT_OK);

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    let settings = p.dir.path().join(".claude/settings.json");
    let line = format!(
        "hook SessionStart in {} resolves to {}",
        settings.display(),
        core.display()
    );
    assert!(out.lines().any(|l| l == line), "{out}");
    assert_eq!(out.matches(" resolves to ").count(), 8, "{out}");
    assert!(out.contains("MCP server in "), "{out}");
}

#[test]
fn doctor_fails_on_a_command_that_is_not_the_installed_executable() {
    let (p, _) = installed_process();
    let other = p.dir.path().join("other/parinn");
    write(&other, "another core", 0o755);
    let command = format!("{} hook SessionStart --key hunter2", other.display());
    register(&p, ".claude/settings.json", &hook(&command));

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{out}");
    assert!(out.contains(", not the installed executable\n"), "{out}");
    assert!(!format!("{out}{err}").contains("hunter2"), "{out}{err}");
    assert_eq!(
        err,
        "parinn doctor: 1 installed commands do not resolve to the installed executable\n"
    );
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    let value: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(value["commands"][0]["registration"], "hook SessionStart");
    assert_eq!(value["commands"][0]["installed"], false);
}

#[test]
fn doctor_fails_on_a_command_that_resolves_to_no_executable() {
    let (mut p, _) = installed_process();
    p.search_path = None;
    register(
        &p,
        ".claude.json",
        &json!({"mcpServers": {"parinn": {"command": "parinn"}}}),
    );

    let (code, out, _) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        out.contains("resolves to no executable, not the installed executable\n"),
        "{out}"
    );
}

#[test]
fn doctor_reads_the_managed_settings_and_managed_servers() {
    let (p, _) = installed_process();
    register(
        &p,
        "harness/managed-settings.json",
        &hook("parinn hook SessionStart"),
    );
    register(
        &p,
        "harness/managed-mcp.json",
        &json!({"mcpServers": {"parinn": {"command": "parinn", "args": ["mcp"]}}}),
    );

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    assert!(out.contains("managed-settings.json resolves to "), "{out}");
    assert!(out.contains("managed-mcp.json resolves to "), "{out}");
}

#[test]
fn doctor_reads_an_installed_parinn_plugin_unless_it_is_turned_off() {
    let (p, core) = installed_process();
    let root = p.dir.path().join("plugin");
    register(
        &p,
        "plugin/hooks/hooks.json",
        &hook("${CLAUDE_PLUGIN_ROOT}/core/parinn hook Stop"),
    );
    write(&root.join("core/parinn"), "the core", 0o755);
    register(
        &p,
        ".claude/plugins/installed_plugins.json",
        &json!({"version": 2, "plugins": {
            "parinn@market": [{"installPath": root}],
            "other@market": [{"installPath": p.dir.path().join("absent")}],
        }}),
    );

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    let copy = core
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("plugin/core/parinn");
    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    assert!(
        out.contains(&format!("resolves to {}\n", copy.display())),
        "{out}"
    );
    register(
        &p,
        ".claude/settings.json",
        &json!({"enabledPlugins": {"parinn@market": false}}),
    );
    let (code, out, _) = p.invoke(&["doctor"], &DEV);
    assert_eq!(code, EXIT_OK);
    assert!(!out.contains(" resolves to "), "{out}");
}

#[test]
fn doctor_fails_on_a_source_it_cannot_read_and_never_quotes_it() {
    let (p, _) = installed_process();
    let path = p.dir.path().join(".claude/settings.json");
    write(&path, "{\"env\": \"hunter2\"", 0o600);

    let (code, _, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.starts_with(&format!(
            "parinn doctor: cannot read installed commands: {}: ",
            path.display()
        )),
        "{err}"
    );
    assert!(!err.contains("hunter2"), "{err}");
}

#[test]
fn doctor_escapes_every_file_name_it_prints() {
    let (p, _) = installed_process();
    let odd = p.dir.path().join("a\nb\u{1b}\u{202e}");
    write(&odd.join("parinn"), "the core", 0o755);
    let command = format!("\"{}\" hook SessionStart", odd.join("parinn").display());
    register(&p, ".claude/settings.json", &hook(&command));

    let (code, out, _) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_OK, "{out}");
    assert!(out.contains("a<U+000A>b<U+001B><U+202E>/parinn"), "{out}");
    assert_eq!(out.lines().count(), 2, "{out}");
    let (_, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert!(out.contains("a<U+000A>b<U+001B><U+202E>/parinn"), "{out}");
}

#[test]
fn doctor_escapes_the_name_of_a_home_it_finds_none_at_and_of_a_loose_file() {
    let (p, _) = installed_process();
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    let odd = p.parinn_home().join("a\nb");
    write(&odd, "x", 0o644);

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        out.ends_with("a<U+000A>b\n") && out.lines().count() == 1,
        "{out}"
    );
    assert!(!err.contains("a\nb"), "{err}");
}

#[test]
fn doctor_on_a_loose_home_also_says_why_the_installed_commands_fail() {
    let (p, _) = installed_process();
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    let store = p.parinn_home().join("store.db");
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o644)).unwrap();
    register(
        &p,
        ".claude/settings.json",
        &hook("/nowhere/parinn hook SessionStart"),
    );

    let (code, _, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.starts_with(
            "parinn doctor: 1 installed commands do not resolve to the installed executable\n"
        ),
        "{err}"
    );
}
