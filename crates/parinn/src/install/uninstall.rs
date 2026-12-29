//! `parinn uninstall [--scope user] [--remove NAME|all] [--keep NAME]`
//! (§9.5): at a terminal, shows each settings change it makes and that it
//! turns capture off (I7), records the widening act turning capture off
//! (OWN-11), which the audit log notes, then removes exactly the
//! registrations `parinn install` added, lists every artifact ParleyInn
//! wrote outside the store with an offer to remove it, removes the ones
//! the principal named, and audits each it left (ADM-02). When ParleyInn
//! refuses the act, nothing changes and the refusal names the harness's
//! own plugin removal.

use std::io::Write;
use std::path::{Path, PathBuf};

use administration::act::Act;
use audit::entry::{Counter, Kind, Occurrence};
use serde_json::Value;

use super::{Change, HOOKS, changes_by, diffs, hook_entry, object};
use crate::act::{Taking, at_terminal, capture_off};
use crate::{Context, EXIT_FAILURE, EXIT_OK, EXIT_USAGE, failed, written};

const OP: &str = "uninstall";

/// What the harness's own plugin removal is, said where ParleyInn
/// refuses to uninstall.
const PLUGIN_REMOVAL: &str =
    "changed nothing; remove the plugin through the harness's own plugin removal";

/// What the act uninstall records stops, said before it is recorded.
const TURNING_OFF: &str = "turning capture off: this node's hook handlers and MCP servers will \
                           record none of its runs' events";

/// An artifact ParleyInn wrote outside the store: its name, where it
/// lies under the ParleyInn home, and whether the name stands for the
/// files that start with the last part of the path.
const ARTIFACTS: [(&str, &str, bool); 6] = [
    ("device-key", "keys/device.key", false),
    ("recovery-key", "keys/recovery.key", false),
    ("seat-keys", "keys/seat-", true),
    ("node-identity", "node-identity", false),
    ("logs", "logs", false),
    ("search-index", "search_index", true),
];

/// `settings` without the hook registrations install added.
pub(super) fn without_hooks(mut settings: Value) -> Result<Value, String> {
    let Ok(hooks) = object(&mut settings, "hooks") else {
        return Ok(settings);
    };
    for hook in HOOKS {
        let ours = hook_entry(hook);
        let Some(list) = hooks.get_mut(hook.name()).and_then(Value::as_array_mut) else {
            continue;
        };
        list.retain(|e| *e != ours);
        if list.is_empty() {
            hooks.remove(hook.name());
        }
    }
    if hooks.is_empty() {
        settings.as_object_mut().map(|m| m.remove("hooks"));
    }

    Ok(settings)
}

/// `config` without the MCP server install added.
pub(super) fn without_server(mut config: Value) -> Result<Value, String> {
    let Ok(servers) = object(&mut config, "mcpServers") else {
        return Ok(config);
    };
    let ours = serde_json::json!({"type": "stdio", "command": "parinn", "args": ["mcp"]});
    if servers.get("parinn") == Some(&ours) {
        servers.remove("parinn");
    }
    if servers.is_empty() {
        config.as_object_mut().map(|m| m.remove("mcpServers"));
    }

    Ok(config)
}

/// The paths of one artifact under `root`.
fn paths_of(root: &Path, (_, rel, prefix): (&str, &str, bool)) -> Vec<PathBuf> {
    if !prefix {
        return vec![root.join(rel)];
    }
    let path = root.join(rel);
    let (dir, start) = (path.parent().map(Path::to_path_buf), path.file_name());
    let entries = dir.and_then(|d| std::fs::read_dir(d).ok());
    let mut found: Vec<PathBuf> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .zip(start)
                .is_some_and(|(n, s)| n.to_string_lossy().starts_with(&*s.to_string_lossy()))
        })
        .collect();
    found.sort();

    found
}

/// Removes `path`, a file or a directory.
fn remove(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// What the flags name.
struct Choice {
    remove: Vec<String>,
    keep: Vec<String>,
}

impl Choice {
    /// Whether the artifact `name` is to go.
    fn removes(&self, name: &str) -> bool {
        let named = |names: &[String], n: &str| names.iter().any(|x| x == n);

        (named(&self.remove, name) || named(&self.remove, "all")) && !named(&self.keep, name)
    }
}

/// The flags, or what is wrong with them.
fn flags(args: impl Iterator<Item = String>) -> Result<Choice, String> {
    let mut args = args;
    let mut choice = Choice {
        remove: Vec::new(),
        keep: Vec::new(),
    };
    while let Some(arg) = args.next() {
        let value = |args: &mut dyn Iterator<Item = String>| {
            args.next()
                .filter(|v| v == "all" || ARTIFACTS.iter().any(|a| a.0 == v))
                .ok_or_else(|| format!("{arg} wants an artifact name or all"))
        };
        match arg.as_str() {
            "--remove" => choice.remove.push(value(&mut args)?),
            "--keep" => choice.keep.push(value(&mut args)?),
            "--scope" if args.next().as_deref() == Some("user") => {}
            "--scope" => return Err("--scope wants user".to_owned()),
            other => return Err(format!("unknown flag {other:?}")),
        }
    }

    Ok(choice)
}

/// Audits one artifact left in place; what to add to its line when the
/// audit failed.
fn left(ctx: &Context, name: &str) -> String {
    let occurrence = Occurrence::Keyed {
        kind: Kind::Dropped,
        counter: Counter::UninstallLeft,
        operation: OP,
        detail: "left in place: ",
        key: name,
    };

    ctx.audit(&occurrence)
        .err()
        .map_or_else(String::new, |e| format!(" (audit it: {e})"))
}

/// `parinn uninstall`.
pub(crate) fn uninstall(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    run(args, ctx, stdout, stderr).unwrap_or_else(|code| code)
}

/// Its steps, each of which may end it with an exit code.
fn run(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<u8, u8> {
    let choice = flags(args).map_err(|e| usage(&e, stderr))?;
    at_terminal(ctx, OP, stderr).map_err(|code| plugin_removal(code, stderr))?;
    let home = ctx.home.as_deref().map(PathBuf::from);
    let home =
        home.ok_or_else(|| super::refused(ctx, OP, "no home", "no home directory", stderr))?;
    let planned = changes_by(&home, [without_hooks, without_server])
        .map_err(|e| super::refused(ctx, OP, "settings unreadable", &e, stderr))?;
    let mut taking = Taking::open(ctx).map_err(|e| failed(OP, &e, stderr))?;
    taking
        .permit(ctx, OP, &Act::CaptureOff, stderr)
        .map_err(|code| plugin_removal(code, stderr))?;
    show(&planned, stdout, stderr)?;
    taking
        .take(ctx, OP, &Act::CaptureOff, stderr)
        .map_err(|code| plugin_removal(code, stderr))?;
    // The act stands without its note, so uninstall goes on, and fails at
    // its end (OPS-07).
    let noted = taking.all_noted().err().unwrap_or(EXIT_OK);
    super::apply_refusing(ctx, OP, &planned, stderr)?;
    let root = taking.home.root().to_path_buf();
    drop(taking);

    Ok(report(ctx, &root, &planned, &choice, stdout, stderr).max(noted))
}

/// Shows the diff of each file `planned` changes, and that capture is
/// turned off, before anything changes (I7, ADM-02). What stdout does not
/// take was not shown, so it ends uninstall.
fn show(planned: &[Change], stdout: &mut dyn Write, stderr: &mut dyn Write) -> Result<(), u8> {
    let shown = writeln!(stdout, "{}{TURNING_OFF}", diffs(planned)).and_then(|()| stdout.flush());

    match written(shown, stderr) {
        EXIT_OK => Ok(()),
        code => Err(code),
    }
}

/// Says the usage failure.
fn usage(problem: &str, stderr: &mut dyn Write) -> u8 {
    let _ = writeln!(stderr, "parinn {OP}: {problem}");

    EXIT_USAGE
}

/// Says where ParleyInn's refusal leaves the principal.
fn plugin_removal(code: u8, stderr: &mut dyn Write) -> u8 {
    let _ = writeln!(stderr, "parinn {OP}: {PLUGIN_REMOVAL}");

    code
}

/// Lists what uninstall did and offers the rest, removing what the
/// principal named.
fn report(
    ctx: &Context,
    root: &Path,
    planned: &[Change],
    choice: &Choice,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let mut out = String::new();
    for c in planned {
        let state = if c.old == c.new {
            "none installed"
        } else {
            "removed"
        };
        out.push_str(&format!("registration {}: {state}\n", c.path.display()));
    }
    let mut artifacts = String::new();
    let mut code = 0;
    for artifact in ARTIFACTS {
        let name = artifact.0;
        let paths = paths_of(root, artifact);
        let present: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
        if present.is_empty() {
            continue;
        }
        let shown: Vec<String> = present.iter().map(|p| p.display().to_string()).collect();
        let failures: Vec<String> = present
            .iter()
            .filter(|_| choice.removes(name))
            .filter_map(|p| remove(p).err().map(|e| format!("{}: {e}", p.display())))
            .collect();
        let _ = (!failures.is_empty())
            .then(|| writeln!(stderr, "parinn {OP}: {}", failures.join("; ")));
        code = code.max(u8::from(!failures.is_empty()) * EXIT_FAILURE);
        if choice.removes(name) && failures.is_empty() {
            artifacts.push_str(&format!(
                "artifact {name}: removed ({})\n",
                shown.join(", ")
            ));
            continue;
        }
        let also = left(ctx, name);
        artifacts.push_str(&format!(
            "artifact {name}: {} (remove with: parinn uninstall --remove {name}){also}\n",
            shown.join(", ")
        ));
    }
    // Said once the artifacts are removed, the device key maybe among them.
    out.push_str(&format!("{}\n{artifacts}", capture_off(ctx)));
    out.push_str(&format!(
        "store {}: only parinn purge removes its content\n",
        root.join("store.db").display()
    ));

    code.max(written(write!(stdout, "{out}"), stderr))
}
