//! The commands installed for ParleyInn's hook handlers and MCP server,
//! as the harness's settings and the plugin register them, and the
//! executable each resolves to, which `parinn doctor` reports (ADM-17).
//! It reads files only: it starts no command. It never says a command's
//! words, which may hold what ParleyInn did not put there.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::Context;
use crate::event::inline;

/// The launcher the plugin carries at `core/parinn` (ADM-01).
const LAUNCHER: &str = include_str!("../../../plugin/launcher.sh");

/// The platform whose executable the launcher starts here, if any.
const PLATFORM: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-amd64")
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some("linux-arm64")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("darwin-arm64")
} else {
    None
};

/// The plugin's root variable, as a command spells it (ADM-17).
const ROOT_VARIABLE: [&str; 2] = ["${CLAUDE_PLUGIN_ROOT}", "$CLAUDE_PLUGIN_ROOT"];

/// One installed command that is ParleyInn's.
struct Command {
    /// The file that registers it.
    source: PathBuf,
    /// `hook <hook>` or `MCP server`.
    registration: String,
    /// The word that names the core executable; empty where the
    /// registration has none.
    program: String,
    /// The plugin that registers it, what its root variable stands for.
    root: Option<PathBuf>,
    /// The `PATH` its own environment sets.
    path: Option<String>,
}

/// One installed command and the executable it resolves to.
pub(crate) struct Resolved {
    source: PathBuf,
    registration: String,
    executable: Option<PathBuf>,
    installed: bool,
}

/// What `parinn doctor` found of the installed commands.
#[derive(Default)]
pub(crate) struct Report {
    commands: Vec<Resolved>,
    /// Why a file that may register commands could not be read.
    unreadable: Vec<String>,
}

impl Report {
    /// One line for each command.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.commands
            .iter()
            .map(|c| {
                let executable = c
                    .executable
                    .as_deref()
                    .map_or_else(|| "no executable".to_owned(), |e| shown(e.as_os_str()));
                let not = if c.installed {
                    ""
                } else {
                    ", not the installed executable"
                };
                format!(
                    "{} in {} resolves to {executable}{not}",
                    inline(&c.registration),
                    shown(c.source.as_os_str()),
                )
            })
            .collect()
    }

    /// The `commands` of `--json`.
    pub(crate) fn json(&self) -> Value {
        self.commands
            .iter()
            .map(|c| {
                json!({
                    "source": shown(c.source.as_os_str()),
                    "registration": inline(&c.registration),
                    "executable": c.executable.as_deref().map(|e| shown(e.as_os_str())),
                    "installed": c.installed,
                })
            })
            .collect()
    }

    /// Why `doctor` fails on the installed commands, one line each;
    /// none when every command resolves to the installed executable.
    pub(crate) fn failures(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .unreadable
            .iter()
            .map(|why| format!("cannot read installed commands: {}", inline(why)))
            .collect();
        let others = self.commands.iter().filter(|c| !c.installed).count();
        if others > 0 {
            out.push(format!(
                "{others} installed commands do not resolve to the installed executable"
            ));
        }

        out
    }
}

/// A path as `doctor` prints it: no character a terminal acts on.
fn shown(path: &OsStr) -> String {
    inline(&path.to_string_lossy())
}

/// The words of a shell command, its quotes taken off.
fn words(command: &str) -> Vec<String> {
    let (mut out, mut word, mut quote) = (Vec::new(), String::new(), None);
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => out.push(std::mem::take(&mut word)),
            _ => word.push(c),
        }
    }
    out.push(word);
    out.retain(|w| !w.is_empty());

    out
}

/// Whether `word` names the core executable.
fn names_core(word: &str) -> bool {
    let name = Path::new(word).file_name();

    name.is_some_and(|n| n == "parinn" || n == "parinn.exe")
}

/// The word of a hook's registration that names the core executable,
/// where it runs `hook`: a shell command's, or the program or an
/// argument of one given with its arguments.
fn hook_program(entry: &Value) -> Option<String> {
    let command = entry["command"].as_str()?;
    let words = match entry["args"].as_array() {
        Some(args) => std::iter::once(command)
            .chain(args.iter().filter_map(Value::as_str))
            .map(str::to_owned)
            .collect(),
        None => words(command),
    };

    words
        .windows(2)
        .find(|w| w[1] == "hook" && names_core(&w[0]))
        .map(|w| w[0].clone())
}

/// ParleyInn's hook commands among the `hooks` of `value`.
fn hooks_of(value: &Value, source: &Path, root: Option<&Path>, out: &mut Vec<Command>) {
    let events = value["hooks"].as_object().into_iter().flatten();
    for (event, entries) in events {
        let entries = entries.as_array().into_iter().flatten();
        let hooks = entries.flat_map(|e| e["hooks"].as_array().into_iter().flatten());
        out.extend(hooks.filter_map(hook_program).map(|program| Command {
            source: source.to_owned(),
            registration: format!("hook {event}"),
            program,
            root: root.map(Path::to_owned),
            path: None,
        }));
    }
}

/// ParleyInn's MCP server among the `mcpServers` of `value`.
fn server_of(value: &Value, source: &Path, root: Option<&Path>, out: &mut Vec<Command>) {
    let Some(server) = value["mcpServers"].get("parinn") else {
        return;
    };
    out.push(Command {
        source: source.to_owned(),
        registration: "MCP server".to_owned(),
        program: server["command"].as_str().unwrap_or_default().to_owned(),
        root: root.map(Path::to_owned),
        path: server["env"]["PATH"].as_str().map(str::to_owned),
    });
}

/// The object `source` holds, empty where absent; where it cannot be
/// read, says so in `report`.
fn object(source: &Path, report: &mut Report) -> Value {
    crate::install::read(source).map_or_else(
        |e| {
            report.unreadable.push(e);
            json!({})
        },
        |(_, value)| value,
    )
}

/// The install paths of the ParleyInn plugins the harness lists as
/// installed, those a settings file turns off left out.
fn plugins(claude: &Path, settings: &[&Value], report: &mut Report) -> Vec<PathBuf> {
    let installed = object(
        &claude.join("plugins").join("installed_plugins.json"),
        report,
    );
    let on = |id: &str| settings.iter().all(|s| s["enabledPlugins"][id] != false);

    installed["plugins"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(id, _)| id.split('@').next() == Some("parinn") && on(id))
        .flat_map(|(_, installs)| installs.as_array().into_iter().flatten())
        .filter_map(|i| i["installPath"].as_str().map(PathBuf::from))
        .collect()
}

/// Every installed command of ParleyInn's: the user's settings', the
/// managed settings' and the plugin's.
fn commands(ctx: &Context, report: &mut Report) -> Vec<Command> {
    let mut out = Vec::new();
    let managed_path = ctx.harness_managed.as_path();
    let managed = object(managed_path, report);
    hooks_of(&managed, managed_path, None, &mut out);
    server_of(&managed, managed_path, None, &mut out);
    let managed_mcp = managed_path.with_file_name("managed-mcp.json");
    server_of(&object(&managed_mcp, report), &managed_mcp, None, &mut out);
    let Some(home) = ctx.home.as_deref().map(Path::new) else {
        return out;
    };
    let claude = home.join(".claude");
    let settings_path = claude.join("settings.json");
    let settings = object(&settings_path, report);
    hooks_of(&settings, &settings_path, None, &mut out);
    let config_path = home.join(".claude.json");
    server_of(&object(&config_path, report), &config_path, None, &mut out);
    for root in plugins(&claude, &[&settings, &managed], report) {
        let hooks = root.join("hooks").join("hooks.json");
        hooks_of(&object(&hooks, report), &hooks, Some(&root), &mut out);
        let mcp = root.join(".mcp.json");
        server_of(&object(&mcp, report), &mcp, Some(&root), &mut out);
    }

    out
}

/// Whether `path` is a file that may be executed.
fn executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| {
        #[cfg(unix)]
        let runs = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
        #[cfg(not(unix))]
        let runs = true;

        meta.is_file() && runs
    })
}

/// `file`, or on Windows the `.exe` it names.
fn program_file(file: PathBuf) -> Option<PathBuf> {
    let exe = cfg!(windows).then(|| file.with_extension("exe"));

    std::iter::once(file).chain(exe).find(|f| executable(f))
}

/// The executable the program word of `command` starts: the word as a
/// path, else the first of that name on `PATH`.
fn found(command: &Command, search_path: Option<&OsStr>) -> Option<PathBuf> {
    let mut program = command.program.clone();
    if let Some(root) = &command.root {
        for variable in ROOT_VARIABLE {
            program = program.replace(variable, &root.to_string_lossy());
        }
    }
    if program.is_empty() {
        return None;
    }
    if program.contains(['/', std::path::MAIN_SEPARATOR]) {
        return program_file(PathBuf::from(program));
    }
    let search_path = command.path.as_deref().map(OsStr::new).or(search_path)?;

    std::env::split_paths(search_path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| program_file(dir.join(&program)))
}

/// The executable `file` starts: itself, but where it is the plugin's
/// launcher, the executable the launcher starts on this platform.
fn launched(file: PathBuf) -> Option<PathBuf> {
    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() == LAUNCHER.len() as u64);
    if !small || std::fs::read(&file).ok()? != LAUNCHER.as_bytes() {
        return Some(file);
    }
    let platform = file.parent()?.join(PLATFORM?).join("parinn");

    executable(&platform).then_some(platform)
}

/// Whether `file` is the installed executable: the same file, or one
/// with its bytes.
fn same_executable(file: &Path, installed: &Path) -> bool {
    let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    if std::fs::canonicalize(installed).is_ok_and(|i| i == file) {
        return true;
    }

    len(file) == len(installed)
        && matches!(
            (std::fs::read(file), std::fs::read(installed)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// The installed commands and the executable each resolves to, the
/// installed one being the executable this process runs.
pub(crate) fn check(ctx: &Context) -> Report {
    let mut report = Report::default();
    // Each executable is compared once, however many commands name it.
    let mut compared: BTreeMap<PathBuf, bool> = BTreeMap::new();
    for command in commands(ctx, &mut report) {
        let executable = found(&command, ctx.search_path.as_deref())
            .and_then(launched)
            .and_then(|file| std::fs::canonicalize(file).ok());
        let installed = executable.as_ref().is_some_and(|file| {
            *compared.entry(file.clone()).or_insert_with(|| {
                let installed = ctx.executable.as_deref();
                installed.is_some_and(|i| same_executable(file, i))
            })
        });
        report.commands.push(Resolved {
            source: command.source,
            registration: command.registration,
            executable,
            installed,
        });
    }

    report
}

#[cfg(unix)]
#[cfg(test)]
mod tests;
