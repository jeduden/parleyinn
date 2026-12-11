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
use serde_json::{Map, Value, json};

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

/// `parent[key]` as the object it is, made empty where absent.
fn object<'a>(parent: &'a mut Value, key: &str) -> Result<&'a mut Map<String, Value>, String> {
    parent
        .as_object_mut()
        .map(|map| map.entry(key).or_insert_with(|| json!({})))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("{key} is not an object"))
}

/// `settings` with the hook registrations added, none twice; refused
/// where `hooks` or one hook's entry is no object or no list.
fn with_hooks(mut settings: Value) -> Result<Value, String> {
    let hooks = object(&mut settings, "hooks")?;
    for hook in HOOKS {
        let entries = hooks
            .entry(hook.name())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("hooks.{} is not a list", hook.name()))?;
        let command = hook_command(hook);
        if !entries.iter().any(|e| registers(e, &command)) {
            entries.push(hook_entry(hook));
        }
    }

    Ok(settings)
}

/// `config` with the MCP server added, unless it names one already;
/// refused where `mcpServers` is no object.
fn with_server(mut config: Value) -> Result<Value, String> {
    object(&mut config, "mcpServers")?
        .entry("parinn")
        .or_insert_with(|| json!({"type": "stdio", "command": "parinn", "args": ["mcp"]}));

    Ok(config)
}

/// The most cells the line diff compares before it shows a whole span
/// as removed and added.
const DIFF_CELLS: usize = 4_000_000;

/// Whether two lines are the same but for the comma that follows a
/// value, which a later sibling adds or takes away.
fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches(',') == b.trim_end_matches(',')
}

/// The line diff of `old` to `new`: removed lines marked `-`, added `+`,
/// the unchanged ones left out.
fn line_diff(old: &str, new: &str) -> Vec<String> {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = old.iter().zip(&new).take_while(|(a, b)| same(a, b)).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    let (old, new) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut out = Vec::new();

    if old.len().saturating_mul(new.len()) > DIFF_CELLS {
        // No removed line is printed: a value of the file stays out of
        // the output; its count says how much changed.
        out.push(format!("- ({} lines)", old.len()));
        out.extend(new.iter().map(|line| format!("+ {line}")));
        return out;
    }
    let mut common = vec![vec![0_u32; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i][j] = if same(old[i], new[j]) {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && same(old[i], new[j]) && common[i][j] > 0 {
            (i, j) = (i + 1, j + 1);
        } else if i < old.len() && (j == new.len() || common[i + 1][j] >= common[i][j + 1]) {
            out.push(format!("- {}", old[i]));
            i += 1;
        } else {
            out.push(format!("+ {}", new[j]));
            j += 1;
        }
    }

    out
}

/// The diff of `change`: its value as written the way install writes it
/// (sorted keys, two-space indentation) to the value it will hold, so
/// only a real change shows and no unchanged value is printed. A file
/// written another way is said to be rewritten.
fn diff(change: &Change) -> Option<String> {
    let (old, new) = (format!("{:#}", change.old), format!("{:#}", change.new));
    let lines = line_diff(&old, &new);
    let rewritten = !change.raw.is_empty() && change.raw.trim_end() != old;
    let note = if rewritten {
        "# rewritten with sorted keys and two-space indentation\n"
    } else {
        ""
    };

    (!lines.is_empty()).then(|| {
        format!(
            "--- {}\n{note}{}\n",
            change.path.display(),
            lines.join("\n")
        )
    })
}

/// An edit of one settings file.
type Edit = fn(Value) -> Result<Value, String>;

/// One file the install changes: its path, the text it holds, what it
/// holds as a value, and what it will hold.
struct Change {
    path: PathBuf,
    raw: String,
    old: Value,
    new: Value,
}

/// The text `path` holds, empty where the file is absent, and that text
/// as a JSON object.
fn read(path: &Path) -> Result<(String, Value), String> {
    let text = std::fs::read_to_string(path).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok(String::new())
        } else {
            Err(format!("{}: {e}", path.display()))
        }
    })?;
    let parsed = if text.is_empty() { "{}" } else { &text };
    let value: Value =
        serde_json::from_str(parsed).map_err(|e| format!("{}: {e}", path.display()))?;

    value
        .is_object()
        .then_some((text, value))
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
        let (raw, old) = read(&path)?;
        let new = apply(old.clone()).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(Change {
            path,
            raw,
            old,
            new,
        });
    }

    Ok(out)
}

/// Writes each change.
fn apply(changes: &[Change]) -> Result<(), String> {
    let mut written: Vec<String> = Vec::new();
    for c in changes.iter().filter(|c| c.old != c.new) {
        let parent = c.path.parent().map(std::fs::create_dir_all);
        parent
            .unwrap_or(Ok(()))
            .and_then(|()| std::fs::write(&c.path, format!("{:#}\n", c.new)))
            .map_err(|e| {
                let kept = written.join(", ");
                format!("{}: {e}; already written: {kept:?}", c.path.display())
            })?;
        written.push(c.path.display().to_string());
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
    // A path that cannot be checked counts as present: managed settings
    // may be in force behind it.
    if ctx.harness_managed.try_exists().unwrap_or(true) {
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
        .filter(|c| c.old != c.new)
        .filter_map(diff)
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
