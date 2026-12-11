//! `parinn install [--scope user] [--yes]` (§9.5): registers the hook
//! handlers and the MCP server in the harness's user settings, shows the
//! diff of every change first, and writes only on `--yes` (ADM-02,
//! I7). While the harness's managed settings are in force it writes
//! nothing and names the managed install path (ADM-03). The commands it
//! registers name `parinn` on `PATH` and carry no path, secret or record
//! content (ADM-17).

use std::io::Write;
use std::path::{Path, PathBuf};

use audit::entry::{Counter, Kind, Occurrence};
use hook::Hook;
use serde_json::{Value, json};

use crate::{Context, EXIT_FAILURE, EXIT_USAGE, written};

const OP: &str = "install";

/// Every hook the contract registers (ADM-01).
const HOOKS: [Hook; 7] = [
    Hook::SessionStart,
    Hook::UserPromptSubmit,
    Hook::PermissionRequest,
    Hook::PreToolUse,
    Hook::PostToolUse,
    Hook::PostToolUseFailure,
    Hook::SessionEnd,
];

/// Where the managed install path is documented (ADM-03).
const MANAGED_PATH_DOC: &str = "docs/security/managed-install.md";

/// The command a hook registers: no path, no argument but its name.
fn hook_command(hook: Hook) -> String {
    format!("parinn hook {}", hook.name())
}

/// A hook's registration entry. The tool hooks match `Bash` alone.
fn hook_entry(hook: Hook) -> Value {
    let command = json!([{"type": "command", "command": hook_command(hook)}]);
    match hook {
        Hook::PreToolUse | Hook::PostToolUse | Hook::PostToolUseFailure => {
            json!({"matcher": "Bash", "hooks": command})
        }
        _ => json!({"hooks": command}),
    }
}

/// Whether `entry` already registers `command`.
fn registers(entry: &Value, command: &str) -> bool {
    entry["hooks"]
        .as_array()
        .is_some_and(|hooks| hooks.iter().any(|h| h["command"] == command))
}

/// `settings` with the hook registrations added, none twice.
fn with_hooks(mut settings: Value) -> Value {
    for hook in HOOKS {
        let entries = &mut settings["hooks"][hook.name()];
        if !entries.is_array() {
            *entries = json!([]);
        }
        let command = hook_command(hook);
        if let Some(list) = entries.as_array_mut()
            && !list.iter().any(|e| registers(e, &command))
        {
            list.push(hook_entry(hook));
        }
    }

    settings
}

/// `config` with the MCP server added, unless it names one already.
fn with_server(mut config: Value) -> Value {
    let server = &mut config["mcpServers"]["parinn"];
    if server.is_null() {
        *server = json!({"type": "stdio", "command": "parinn", "args": ["mcp"]});
    }

    config
}

/// The lines `new` adds to `old`, as a diff of `path`.
fn diff(path: &Path, old: &Value, new: &Value) -> Option<String> {
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let before = pretty(old);
    let known: Vec<&str> = before.lines().collect();
    let after = pretty(new);
    let added: Vec<String> = after
        .lines()
        .filter(|line| !known.contains(line))
        .map(|line| format!("+ {line}"))
        .collect();

    (!added.is_empty()).then(|| format!("--- {}\n{}\n", path.display(), added.join("\n")))
}

/// An edit of one settings file.
type Edit = fn(Value) -> Value;

/// One file the install changes: its path, what it holds, what it will.
struct Change {
    path: PathBuf,
    old: Value,
    new: Value,
}

/// Reads `path` as a JSON object, an empty one where the file is absent.
fn read(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok("{}".to_owned())
        } else {
            Err(format!("{}: {e}", path.display()))
        }
    })?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;

    value
        .is_object()
        .then_some(value)
        .ok_or_else(|| format!("{}: not a JSON object", path.display()))
}

/// The changes the install makes under `home`.
fn changes(home: &Path) -> Result<Vec<Change>, String> {
    let targets: [(PathBuf, Edit); 2] = [
        (home.join(".claude").join("settings.json"), with_hooks),
        (home.join(".claude.json"), with_server),
    ];
    let mut out = Vec::new();
    for (path, apply) in targets {
        let old = read(&path)?;
        let new = apply(old.clone());
        out.push(Change { path, old, new });
    }

    Ok(out)
}

/// Writes each change.
fn apply(changes: &[Change]) -> Result<(), String> {
    for c in changes.iter().filter(|c| c.old != c.new) {
        let text = serde_json::to_string_pretty(&c.new).map_err(|e| e.to_string())?;
        let parent = c.path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .and_then(|()| std::fs::write(&c.path, format!("{text}\n")))
            .map_err(|e| format!("{}: {e}", c.path.display()))?;
    }

    Ok(())
}

/// Audits and says a refusal; nothing was written.
fn refused(ctx: &Context, detail: &'static str, shown: &str, stderr: &mut dyn Write) -> u8 {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::InstallRefused,
        operation: OP,
        detail,
    };
    let also = ctx
        .audit(&occurrence)
        .err()
        .map_or_else(String::new, |e| format!("; audit it: {e}"));
    let _ = writeln!(stderr, "parinn {OP}: refused: {shown}{also}");

    EXIT_FAILURE
}

/// The two flags, or the usage failure.
fn flags(args: impl Iterator<Item = String>) -> Result<bool, String> {
    let mut args = args;
    let mut yes = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--yes" => yes = true,
            "--scope" if args.next().as_deref() == Some("user") => {}
            "--scope" => return Err("--scope wants user".to_owned()),
            other => return Err(format!("unknown flag {other:?}")),
        }
    }

    Ok(yes)
}

/// `parinn install`.
pub(crate) fn install(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let yes = match flags(args) {
        Ok(yes) => yes,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    if ctx.harness_managed.exists() {
        let shown = format!(
            "the harness's managed settings are in force and never written; install through the managed install path, documented in {MANAGED_PATH_DOC}"
        );
        return refused(ctx, "managed settings in force", &shown, stderr);
    }
    let Some(home) = ctx.home.as_deref().map(PathBuf::from) else {
        return refused(ctx, "no home", "no home directory", stderr);
    };
    let planned = match changes(&home) {
        Ok(planned) => planned,
        Err(e) => return refused(ctx, "settings unreadable", &e, stderr),
    };
    let shown: String = planned
        .iter()
        .filter_map(|c| diff(&c.path, &c.old, &c.new))
        .collect();
    if shown.is_empty() {
        return written(writeln!(stdout, "already installed"), stderr);
    }
    if !yes {
        let _ = write!(stdout, "{shown}");
        return refused(ctx, "declined", "declined; pass --yes to apply", stderr);
    }
    if let Err(e) = apply(&planned) {
        return refused(ctx, "settings unwritten", &e, stderr);
    }

    written(writeln!(stdout, "{shown}installed"), stderr)
}

#[cfg(test)]
mod tests;
