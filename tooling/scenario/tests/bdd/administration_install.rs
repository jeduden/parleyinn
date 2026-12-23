//! The steps of SRS §5.8's install rows. `@ADM-03`: the harness's
//! managed settings are detected and never written, and ParleyInn's
//! first start through the hook handlers creates the personal room as
//! its device seat's first act. `@ADM-17`: by `parinn install --yes`,
//! by the plugin and by the managed install path, the installed commands
//! name the core executable through the plugin's root variable or on
//! `PATH`, carry no home path, secret or record text, and
//! `parinn doctor` reports the executable each resolves to and fails on
//! another.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ::record::event::EventKind;
use cucumber::{given, then, when};
use serde_json::{Value, json};
use store::Store;

use crate::World;
use crate::record::{home, last_run, person_command, run_core, run_core_at_terminal, set_env};

/// What the install steps track: the managed settings the scenario wrote.
#[derive(Debug, Default)]
pub struct InstallSteps {
    managed: Option<(PathBuf, Vec<u8>)>,
    /// The files that register the installed commands of an `@ADM-17` row.
    registered: Vec<PathBuf>,
    /// The `PATH` the harness would search, the installed executable on it.
    search_path: Option<PathBuf>,
}

fn inst(w: &mut World) -> &mut InstallSteps {
    w.section::<InstallSteps>()
}

#[given(
    regex = r"^a file of the harness's managed settings that registers ParleyInn's hook handlers$"
)]
fn managed_settings(w: &mut World) -> Result<(), String> {
    let path = w.home.join("harness-managed-settings.json");
    let bytes = serde_json::to_vec_pretty(&json!({
        "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "parinn hook SessionStart"}]}]}
    }))
    .map_err(|e| e.to_string())?;
    fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    set_env(
        w,
        "PARINN_TEST_HARNESS_MANAGED",
        &path.display().to_string(),
    );
    inst(w).managed = Some((path, bytes));
    Ok(())
}

#[when(regex = r"^an agent runs, so that ParleyInn first starts through those hook handlers$")]
fn first_start_through_hooks(w: &mut World) -> Result<(), String> {
    let input = json!({
        "hook_event_name": "SessionStart",
        "session_id": "686aa14f-b535-45bc-9ed0-5400ea84bec7",
        "source": "startup",
        "cwd": w.home.display().to_string(),
    })
    .to_string();
    run_core(w, &["hook", "SessionStart"], Some(input.as_bytes()))?;
    // The run's transcript is what starts the node: a hook handler only
    // observes (I9).
    crate::administration::agent_runs_or_refused(w)
}

#[then(
    regex = r"^the node's personal room exists, its create room act the first act of the principal's device seat, recorded at ParleyInn's first start$"
)]
fn personal_room_first_act(w: &mut World) -> Result<(), String> {
    let home = home(w)?;
    let store = Store::open(&home.store()).map_err(|e| e.to_string())?;
    // The genesis log's `minted` key event comes first, then the room.
    for writer in store.writers().map_err(|e| e.to_string())? {
        let log = store.log(writer).map_err(|e| e.to_string())?;
        if log
            .get(1)
            .is_some_and(|s| s.link.header.kind == EventKind::CreateRoom)
        {
            return Ok(());
        }
    }
    Err("no seat's second event is a create room act".to_owned())
}

#[then(regex = r"^that file of the harness's managed settings is byte-identical to before$")]
fn managed_untouched(w: &mut World) -> Result<(), String> {
    let (path, before) = inst(w)
        .managed
        .clone()
        .ok_or("no managed settings were given")?;
    let now = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if now == before {
        return Ok(());
    }
    Err(format!("{} changed", path.display()))
}

#[then(
    regex = r"^the output states that the harness's managed settings are in force and names the documented managed install path$"
)]
fn names_managed_path(w: &mut World) -> Result<(), String> {
    let out = last_run(w)?;
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let doc = "docs/security/managed-install.md";
    if !err.contains("managed settings are in force") || !err.contains(doc) {
        return Err(format!("the output was: {}", err.trim()));
    }
    if !testkit::repo_root().join(doc).exists() {
        return Err(format!("{doc} does not exist"));
    }
    Ok(())
}

#[given(regex = r"^an isolated ParleyInn home whose path lies under the OS user's home directory$")]
fn home_under_os_home(w: &mut World) -> Result<(), String> {
    if w.parinn_home.starts_with(&w.home) {
        return Ok(());
    }
    Err("the ParleyInn home lies outside the OS user's home".to_owned())
}

#[given(regex = r"^a record holding events and pins$")]
fn record_with_pins(w: &mut World) -> Result<(), String> {
    run_core_at_terminal(w, &["pin", "add", "Never push directly to main"])?;
    let ok = last_run(w)?.status.success();
    ok.then_some(())
        .ok_or_else(|| "parinn pin add failed".to_owned())
}

/// The directory of the installed executable, which `PATH` names.
fn core_dir() -> Result<PathBuf, String> {
    let core = testkit::core_executable()?;
    let dir = core.parent().map(Path::to_owned);
    dir.ok_or_else(|| "the core executable is in no directory".to_owned())
}

/// Puts `first` before the runner's own `PATH`, which the confinement
/// that starts the core needs, for the commands from here on.
fn search_first(w: &mut World, first: &[&Path]) -> Result<(), String> {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let dirs = first.iter().map(|d| d.to_path_buf());
    let joined = std::env::join_paths(dirs.chain(std::env::split_paths(&inherited)))
        .map_err(|e| e.to_string())?;
    set_env(w, "PATH", &joined.to_string_lossy());
    Ok(())
}

/// Records where the row's commands are registered and what `PATH` the
/// harness would give them.
fn installed(w: &mut World, registered: Vec<PathBuf>) -> Result<(), String> {
    let dir = core_dir()?;
    search_first(w, &[&dir])?;
    let steps = inst(w);
    steps.registered = registered;
    steps.search_path = Some(dir);
    Ok(())
}

#[when(regex = r#"^ParleyInn is installed by running "parinn install --yes"$"#)]
fn installed_by_install(w: &mut World) -> Result<(), String> {
    person_command(w, "install --yes")?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "parinn install exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let files = [".claude/settings.json", ".claude.json"].map(|rel| w.home.join(rel));
    installed(w, files.to_vec())
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, value.to_string()));
    written.map_err(|e| format!("{}: {e}", path.display()))
}

/// The plugin, built and listed as installed the way Claude Code 2.1.355
/// lists one in its `installed_plugins.json`.
#[when(regex = r"^ParleyInn is installed by the Claude Code plugin$")]
fn installed_by_plugin(w: &mut World) -> Result<(), String> {
    crate::administration_plugin::build_bundle(w)?;
    let root = crate::administration_plugin::plugin(w)?;
    write_json(
        &w.home.join(".claude/plugins/installed_plugins.json"),
        &json!({"version": 2, "plugins": {"parinn@local": [{"scope": "user", "installPath": root}]}}),
    )?;
    let files = vec![root.join("hooks/hooks.json"), root.join(".mcp.json")];
    installed(w, files)
}

/// The registrations docs/security/managed-install.md has an
/// administrator add: the hooks to the managed settings, the MCP server
/// to the managed MCP file beside them.
#[when(regex = r"^ParleyInn is installed by the managed install path$")]
fn installed_by_managed_path(w: &mut World) -> Result<(), String> {
    let settings = w.home.join("managed/managed-settings.json");
    let servers = settings.with_file_name("managed-mcp.json");
    let hooks: serde_json::Map<String, Value> = crate::administration_plugin::HOOK_CONTRACT
        .iter()
        .map(|(hook, matcher, _)| {
            let command = json!({"type": "command", "command": format!("parinn hook {hook}")});
            let mut entry = json!({"hooks": [command]});
            if let Some(matcher) = matcher {
                entry["matcher"] = json!(matcher);
            }
            ((*hook).to_owned(), json!([entry]))
        })
        .collect();
    write_json(&settings, &json!({ "hooks": hooks }))?;
    write_json(
        &servers,
        &json!({"mcpServers": {"parinn": {"command": "parinn", "args": ["mcp"]}}}),
    )?;
    set_env(
        w,
        "PARINN_TEST_HARNESS_MANAGED",
        &settings.display().to_string(),
    );
    installed(w, vec![settings, servers])
}

/// What the row's install wrote.
fn registrations(w: &mut World) -> Result<Vec<Value>, String> {
    inst(w)
        .registered
        .iter()
        .map(|path| {
            let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect()
}

/// Every command string and argument the registrations carry.
fn commands(files: &[Value]) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(map) => {
                for (k, v) in map {
                    if k == "command" || k == "args" || k == "env" {
                        out.push(v.to_string());
                    } else {
                        walk(v, out);
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    files.iter().for_each(|f| walk(f, &mut out));
    out
}

#[then(
    regex = r#"^each hook command and the MCP server command it registers, with their arguments and environment, names the core executable through the plugin's root variable or on "PATH"$"#
)]
fn commands_name_the_core_on_path(w: &mut World) -> Result<(), String> {
    let found = commands(&registrations(w)?);
    let bad: Vec<&String> = found
        .iter()
        .filter(|c| {
            c.starts_with('"')
                && !c.starts_with("\"parinn\"")
                && !c.starts_with("\"parinn ")
                && !c.starts_with("\"${CLAUDE_PLUGIN_ROOT}/")
        })
        .collect();
    if found.is_empty() || !bad.is_empty() {
        return Err(format!("commands found {found:?}, not on PATH: {bad:?}"));
    }
    Ok(())
}

#[then(
    regex = r"^none of them spells a path under the OS user's home directory, the ParleyInn home's included$"
)]
fn no_home_path(w: &mut World) -> Result<(), String> {
    let text = commands(&registrations(w)?).join("\n");
    let home = w.home.display().to_string();
    (!text.contains(&home))
        .then_some(())
        .ok_or_else(|| format!("a command spells {home}: {text}"))
}

#[then(regex = r"^none of them carries a secret, a key, a token or any text from the record$")]
fn no_record_text(w: &mut World) -> Result<(), String> {
    let text = commands(&registrations(w)?).join("\n");
    for word in ["Never push directly", "686aa14f", "token", "secret", "key"] {
        if text.contains(word) {
            return Err(format!("a command carries {word:?}: {text}"));
        }
    }
    Ok(())
}

/// Runs `parinn doctor --json` and gives its `commands`.
fn diagnosed(w: &mut World) -> Result<Vec<Value>, String> {
    person_command(w, "doctor --json")?;
    let out = last_run(w)?;
    let text = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(&text).map_err(|e| {
        let err = String::from_utf8_lossy(&out.stderr);
        format!("{e}: {text}{err}")
    })?;
    let commands = value["commands"].as_array().cloned();
    commands.ok_or_else(|| format!("no commands in {text}"))
}

#[then(regex = r#"^"parinn doctor" reports the executable each of them resolves to$"#)]
fn doctor_reports_each(w: &mut World) -> Result<(), String> {
    let commands = diagnosed(w)?;
    // Each hook and the MCP server.
    let all = crate::administration_plugin::HOOK_CONTRACT.len() + 1;
    let resolved = |c: &&Value| c["executable"].is_string() && c["installed"] == true;
    let found = commands.iter().filter(resolved).count();
    let out = last_run(w)?;
    if found != all || commands.len() != all || !out.status.success() {
        return Err(format!(
            "{found} of {all} commands resolve, {}: {commands:?}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

/// Puts another executable where the row's commands resolve: over the
/// plugin's own for this platform, else first on `PATH`.
fn replace_executable(w: &mut World) -> Result<(), String> {
    let plugin = crate::administration_plugin::plugin(w);
    let platform = crate::administration_plugin::host().replace("parinn-", "");
    let other = match plugin {
        Ok(root) => root.join("core").join(platform).join("parinn"),
        Err(_) => w.home.join("other/parinn"),
    };
    let dir = other.parent().map(Path::to_owned).unwrap_or_default();
    fs::create_dir_all(&dir)
        .and_then(|()| fs::write(&other, "#!/bin/sh\n"))
        .and_then(|()| fs::set_permissions(&other, fs::Permissions::from_mode(0o755)))
        .map_err(|e| format!("{}: {e}", other.display()))?;
    let installed = inst(w).search_path.clone().ok_or("nothing is installed")?;
    search_first(w, &[&dir, &installed])
}

#[then(regex = r#"^"parinn doctor" fails when one of them is not the installed one$"#)]
fn doctor_fails_on_another(w: &mut World) -> Result<(), String> {
    replace_executable(w)?;
    let commands = diagnosed(w)?;
    let out = last_run(w)?;
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let failed = out.status.code() == Some(1)
        && err.contains("do not resolve to the installed executable")
        && commands.iter().any(|c| c["installed"] == false);
    failed
        .then_some(())
        .ok_or_else(|| format!("doctor exited {}: {commands:?}: {err}", out.status))
}
