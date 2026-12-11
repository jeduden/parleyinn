//! The steps of SRS §5.8's install rows. `@ADM-03`: the harness's
//! managed settings are detected and never written, and ParleyInn's
//! first start through the hook handlers creates the personal room as
//! its device seat's first act. `@ADM-17`, the row that runs
//! `parinn install --yes`: the commands install registers name the core
//! executable on `PATH` and carry no home path, secret or record text.

use std::fs;

use ::record::event::EventKind;
use cucumber::{given, then, when};
use serde_json::{Value, json};
use store::Store;

use crate::World;
use crate::record::{home, last_run, person_command, run_core, run_core_at_terminal, set_env};

/// What the install steps track: the managed settings the scenario wrote.
#[derive(Debug, Default)]
pub struct InstallSteps {
    managed: Option<(std::path::PathBuf, Vec<u8>)>,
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

#[when(regex = r#"^ParleyInn is installed by running "parinn install --yes"$"#)]
fn installed_by_install(w: &mut World) -> Result<(), String> {
    person_command(w, "install --yes")?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "parinn install exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

/// What install wrote: the user settings and the MCP registration.
fn registrations(w: &World) -> Result<Vec<Value>, String> {
    [".claude/settings.json", ".claude.json"]
        .iter()
        .map(|rel| {
            let path = w.home.join(rel);
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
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
            c.starts_with('"') && !c.starts_with("\"parinn\"") && !c.starts_with("\"parinn ")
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
