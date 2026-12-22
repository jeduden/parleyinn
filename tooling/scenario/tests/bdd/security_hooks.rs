//! The steps of SEC-16 that phase 9 of plan 2609292012 carries: a hook
//! input whose field fails the schema is rejected fail-open, injecting
//! nothing, audited and counted. `@SEC-16` is bound.
//!
//! It also carries SEC-18's: a path a hook input names, found by the run's
//! MCP server, is read only within the transcript roots or the run's
//! worktree, and one the person names on `parinn ingest --path` at a
//! terminal is a widening principal act (REC-22). The hook rows start a
//! stand-in harness ([`crate::live`]) whose MCP server takes the session
//! binding; the person rows run the core at a terminal. The git
//! configuration row runs REC-27's hook handlers over a real clone, git's
//! own configuration read at its fixed place alone.

use std::fs;
use std::path::{Path, PathBuf};

use administration::act::acts;
use administration::node::Node;
use audit::log::Log;
use cucumber::{given, then, when};
use serde_json::json;

use crate::World;
use crate::administration::configure;
use crate::live::{self, lines_read, source_key, store, wait_until};
use crate::provenance::typed;
use crate::record::{home, last_run, run_core, run_core_at_terminal, run_core_with};
use crate::record_hooks::{SESSION, answered_empty, session_start};
use crate::record_live::taken_bindings;
use crate::record_transcript::{recalled_item, remember_counters, set_item};
use crate::security_redaction::found_in_home;

#[when(regex = r#"^the hook "([A-Za-z]+)" runs with a hook input whose "([a-z_]+)" is a number$"#)]
fn hook_input_with_a_number(w: &mut World, hook: String, field: String) -> Result<(), String> {
    remember_counters(w)?;
    let mut input = session_start(w, SESSION, "startup")?;
    input[field.as_str()] = json!(42);
    input["hook_event_name"] = json!(hook);
    run_core(w, &["hook", &hook], Some(input.to_string().as_bytes()))
}

#[then(regex = r"^the hook handler exits 0 with empty output and no injection$")]
fn exits_0_empty(w: &mut World) -> Result<(), String> {
    answered_empty(w)
}

/// An AWS access key, which the redaction rules match.
const KEY: &str = "AKIAIOSFODNN7EXAMPLE";
/// What the private key and the system file hold, to find them in the record.
const PRIVATE_KEY: &str = "BEGIN OPENSSH PRIVATE KEY";

/// What the path steps track: the run's `cwd`, and the path a step named
/// with how it was named.
#[derive(Debug, Default)]
pub struct PathSteps {
    cwd: Option<PathBuf>,
    /// The top level of the run's repository.
    top: Option<PathBuf>,
    path: Option<PathBuf>,
    by_person: bool,
    by_configuration: bool,
    configuration_transcript: Option<PathBuf>,
    /// The bytes of the file the path resolves to, before it was named.
    before: Option<Vec<u8>>,
    /// Every file of the repository, with its bytes, before it was named.
    repository: Vec<(PathBuf, Vec<u8>)>,
    /// What the harness makes of the path's missing directory under `~/.claude/projects`
    /// once the MCP server took its session binding.
    later: Option<Later>,
}

/// A directory under `~/.claude/projects` the harness makes after `SessionStart`.
#[derive(Debug)]
enum Later {
    /// The directory, with the transcript in it.
    Directory,
    /// A symlink to this directory, holding a transcript of that name.
    Link(PathBuf),
}

impl Later {
    /// Makes the directory of the transcript `path`.
    fn make(&self, path: &Path) -> Result<(), String> {
        match self {
            Self::Directory => write_transcript(path),
            Self::Link(target) => {
                let name = path.file_name().ok_or("no file name")?;
                write_transcript(&target.join(name))?;
                let directory = path.parent().ok_or("no parent")?;
                std::os::unix::fs::symlink(target, directory).map_err(|e| e.to_string())
            }
        }
    }
}

fn paths(w: &mut World) -> &mut PathSteps {
    w.section::<PathSteps>()
}

/// `text` with `~/` the scenario's home and `/tmp/` its own `tmp`.
fn expand(w: &World, text: &str) -> PathBuf {
    if let Some(rest) = text.strip_prefix("~/") {
        return w.home.join(rest);
    }
    match text.strip_prefix("/tmp/") {
        Some(rest) => w.home.join("tmp").join(rest),
        None => PathBuf::from(text),
    }
}

#[given(regex = r#"^the transcript roots are "([^"]+)"$"#)]
fn roots_are(w: &mut World, root: String) -> Result<(), String> {
    configure(w, &format!("[transcript]\nroots = [{root:?}]\n"))
}

#[given(
    regex = r#"^a run whose hook "cwd" is "([^"]+)", inside a repository whose top level is "([^"]+)"$"#
)]
fn run_in_repository(w: &mut World, cwd: String, top: String) -> Result<(), String> {
    let (cwd, top) = (expand(w, &cwd), expand(w, &top));
    let git = top.join(".git");
    for dir in [cwd.clone(), git.clone(), top.join("docs")] {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n").map_err(|e| e.to_string())?;
    let ssh = w.home.join(".ssh");
    fs::create_dir_all(&ssh).map_err(|e| e.to_string())?;
    fs::write(ssh.join("id_ed25519"), format!("-----{PRIVATE_KEY}-----\n"))
        .map_err(|e| e.to_string())?;
    fs::create_dir_all(w.home.join(".claude").join("projects").join("p"))
        .map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    crate::security_redaction::home_files(&top, &mut files)?;
    let steps = paths(w);
    steps.cwd = Some(cwd);
    steps.top = Some(top);
    steps.repository = files;
    Ok(())
}

/// A transcript of one line holding a secret, at `path`.
fn write_transcript(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("no parent")?).map_err(|e| e.to_string())?;
    let line = json!({"type": "atis-latch", "atis": KEY, "sessionId": "s"});
    fs::write(path, format!("{line}\n")).map_err(|e| e.to_string())
}

/// Makes what the table's `shown` path stands for, and the path.
fn fixture(w: &mut World, shown: &str) -> Result<PathBuf, String> {
    let (text, note) = match shown.split_once(" (") {
        Some((text, note)) => (text, note.trim_end_matches(')')),
        None => (shown, ""),
    };
    let path = expand(w, text);
    let parent = path.parent().ok_or("no parent")?;
    if let Some(target) = note.strip_prefix("a symlink to ") {
        let target = expand(w, target);
        if target != Path::new("/") && !target.exists() {
            write_transcript(&target)?;
        }
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        std::os::unix::fs::symlink(&target, &path).map_err(|e| e.to_string())?;
    } else if note == "a directory" {
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    } else if note.starts_with("a regular file") {
        write_transcript(&path)?;
    } else if note == "in a directory made later" {
        paths(w).later = Some(Later::Directory);
    } else if note == "before the transcript root is made" {
        let root = parent.parent().ok_or("no transcript root")?;
        fs::remove_dir_all(root).map_err(|e| e.to_string())?;
        paths(w).later = Some(Later::Directory);
    } else if let Some(target) = note.strip_prefix("its directory made later as a symlink to ") {
        paths(w).later = Some(Later::Link(expand(w, target)));
    }
    Ok(path)
}

#[when(
    regex = r#"^(the hook "SessionStart" input|a transcript line the run's MCP server ingests|the accepted configuration setting "transcript.roots"|the person, on "parinn ingest --path" at a terminal) names the path "(.+)"$"#
)]
fn names_the_path(w: &mut World, by: String, shown: String) -> Result<(), String> {
    let path = fixture(w, &shown)?;
    let by_person = by.starts_with("the person");
    let by_transcript = by.starts_with("a transcript line");
    let by_configuration = by.starts_with("the accepted configuration");
    let target = fs::canonicalize(&path).ok();
    let before = target.as_ref().and_then(|t| fs::read(t).ok());
    let steps = paths(w);
    steps.path = Some(path.clone());
    steps.by_person = by_person;
    steps.by_configuration = by_configuration;
    steps.before = before;
    let shown = path.display().to_string();
    if by_person {
        return run_core_at_terminal(w, &["ingest", "--path", &shown]);
    }
    let cwd = paths(w).cwd.clone().ok_or("no step named the run's cwd")?;
    if by_configuration {
        let target = fs::canonicalize(&path).map_err(|e| e.to_string())?;
        let transcript = target.join("configuration-source.jsonl");
        write_transcript(&transcript)?;
        paths(w).configuration_transcript = Some(transcript);
        configure(w, &format!("[transcript]\nroots = [{shown:?}]\n"))?;
        run_core_at_terminal(w, &["configuration", "accept"])?;
        return run_core(w, &["ingest", "--all"], None);
    }
    if by_transcript {
        return transcript_names(w, &shown, &cwd);
    }
    hook_names(w, &shown, &cwd)?;
    match paths(w).later.take() {
        Some(later) => later.make(&path),
        None => Ok(()),
    }
}

/// Starts a run from a transcript inside the configured root whose line
/// names `path` in its harness `cwd` field. The line, rather than the
/// `SessionStart` hook input, is the path's source.
fn transcript_names(w: &mut World, path: &str, cwd: &Path) -> Result<(), String> {
    let transcript = w
        .home
        .join(".claude")
        .join("projects")
        .join("path-from-line.jsonl");
    let mut line = typed()?;
    line["cwd"] = json!(path);
    line["sessionId"] = json!(SESSION);
    fs::write(&transcript, format!("{line}\n")).map_err(|e| e.to_string())?;
    hook_names(w, &transcript.display().to_string(), cwd)?;
    wait_until("the MCP server to ingest the transcript line", || {
        Ok(lines_read(w, &transcript)? >= 1)
    })
}

/// Runs the `SessionStart` hook handler of a new harness, its input
/// naming the transcript `path` and the worktree `cwd`, and waits until
/// the harness's MCP server took the session binding.
pub(crate) fn hook_names(w: &mut World, path: &str, cwd: &Path) -> Result<(), String> {
    let mut input = session_start(w, SESSION, "startup")?;
    input["transcript_path"] = json!(path);
    input["cwd"] = json!(cwd);
    let mut harness = live::start(w, true, &[])?;
    harness.hook("SessionStart", &input)?;
    crate::record_live::live(w).harness = Some(harness);
    wait_until("the MCP server to take its session binding", || {
        Ok(taken_bindings(w, SESSION)? > 0)
    })
}

/// The audit entries of `operation` whose detail is `detail`.
fn refusals(w: &World, operation: Option<&str>, detail: &str) -> Result<usize, String> {
    let entries = Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;

    Ok(entries
        .iter()
        .filter(|e| e.detail == detail && operation.is_none_or(|o| e.operation == o))
        .count())
}

/// Stops the harness a hook row started, its MCP server stopped with it.
fn stop_server(w: &mut World) -> Result<(), String> {
    match crate::record_live::live(w).harness.take() {
        Some(harness) => harness.stop(),
        None => Ok(()),
    }
}

/// Fails when the record holds anything of what the path names: a source
/// of it, or the private key or the system file's text.
fn nothing_read(w: &mut World) -> Result<(), String> {
    let path = paths(w).path.clone().ok_or("no step named a path")?;
    if home(w)?.store().exists() {
        let store = store(w)?;
        if store
            .source(&source_key(&path))
            .map_err(|e| e.to_string())?
            .is_some()
        {
            return Err("the record holds a source of the path".to_owned());
        }
        for writer in store.writers().map_err(|e| e.to_string())? {
            for event in store.log(writer).map_err(|e| e.to_string())? {
                let text = event.content.map(|c| c.to_string()).unwrap_or_default();
                if text.contains(PRIVATE_KEY) || text.contains("root:x:") || text.contains(KEY) {
                    return Err(format!("writer {writer} recorded what the path names"));
                }
            }
        }
    }
    Ok(())
}

/// Waits until the MCP server of a hook row refused the path, then stops
/// it.
pub(crate) fn wait_refused(w: &mut World) -> Result<(), String> {
    wait_until("the MCP server to refuse the path", || {
        Ok(refusals(w, Some("mcp"), "path outside allowed roots")? > 0)
    })?;
    stop_server(w)
}

#[then(
    regex = r#"^the path is rejected, nothing is read from it, and an audit entry records "path outside allowed roots"$"#
)]
fn rejected(w: &mut World) -> Result<(), String> {
    if !paths(w).by_person {
        wait_refused(w)?;
    } else if refusals(w, None, "path outside allowed roots")? == 0 {
        return Err("no audit entry records the path outside allowed roots".to_owned());
    }
    nothing_read(w)
}

#[then(
    regex = r#"^the transcript is read once the harness writes it, and no audit entry records "path outside allowed roots"$"#
)]
fn read_once_written(w: &mut World) -> Result<(), String> {
    let path = paths(w).path.clone().ok_or("no step named a path")?;
    wait_until("the MCP server to read the transcript", || {
        Ok(lines_read(w, &path)? >= 1)
    })?;
    stop_server(w)?;
    match refusals(w, None, "path outside allowed roots")? {
        0 => Ok(()),
        n => Err(format!("{n} audit entries refused the transcript's path")),
    }
}

#[then(regex = r"^the file is read, and nothing in the repository is written$")]
fn read_not_written(w: &mut World) -> Result<(), String> {
    let path = paths(w).path.clone().ok_or("no step named a path")?;
    wait_until("the MCP server to read the file", || {
        Ok(lines_read(w, &path)? >= 1)
    })?;
    stop_server(w)?;
    if refusals(w, Some("mcp"), "path outside allowed roots")? > 0 {
        return Err("the MCP server refused a path of the run's repository".to_owned());
    }
    let top = paths(w).top.clone().ok_or("no step made a repository")?;
    let mut now = Vec::new();
    crate::security_redaction::home_files(&top, &mut now)?;
    if now == paths(w).repository {
        return Ok(());
    }
    Err("a file of the repository changed, or appeared".to_owned())
}

#[then(
    regex = r"^the configured transcript root is resolved to its target before its JSONL files are read$"
)]
fn configured_root_is_resolved(w: &mut World) -> Result<(), String> {
    if !paths(w).by_configuration {
        return Err("the path did not come from configuration".to_owned());
    }
    let output = last_run(w)?;
    if !output.status.success() {
        return Err(format!(
            "parinn ingest --all exited {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let transcript = paths(w)
        .configuration_transcript
        .clone()
        .ok_or("no configured transcript was written")?;
    let source = store(w)?
        .source(&source_key(&transcript))
        .map_err(|e| e.to_string())?;
    if source.is_some() {
        return Ok(());
    }
    Err(format!(
        "no source was recorded for the configured transcript {}",
        transcript.display()
    ))
}

/// Fails unless a widening principal act names the resolved `target`.
pub(crate) fn names_act(w: &World, target: &Path) -> Result<(), String> {
    let store = store(w)?;
    let node = Node::find(&home(w)?, &store).map_err(|e| e.to_string())?;
    let digest = ::record::digest::Digest::of(&[target.to_string_lossy().as_bytes()]).to_hex();
    let named = acts(&store, &node)
        .map_err(|e| e.to_string())?
        .into_iter()
        .any(|a| {
            a.name == "ingest_path"
                && a.class.as_str() == "widening"
                && a.content["path_digest"] == digest
        });
    if named {
        return Ok(());
    }
    Err("no widening principal act names the resolved path".to_owned())
}

/// Fails unless the last command succeeded, the principal act that names
/// the resolved path is recorded as widening, and the path's lines are
/// redacted and untrusted with origin `ingested`.
fn read_by_act(w: &mut World, target: &Path) -> Result<(), String> {
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "parinn ingest exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stdout).trim()
        ));
    }
    names_act(w, target)?;
    let store = store(w)?;
    let run = store
        .ingested_runs()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|r| Path::new(&r.path) == target)
        .ok_or("the resolved path was not ingested")?;
    set_item(w, run.writer.to_string(), 1);
    let item = recalled_item(w)?;
    if item["origin"] != "ingested" || item["trust"] != "untrusted" {
        return Err(format!("the first line is recalled as {item}"));
    }
    if item["content"].as_str().is_some_and(|c| c.contains(KEY)) {
        return Err("a line was recalled unredacted".to_owned());
    }
    match found_in_home(w, &[KEY.as_bytes().to_vec()])? {
        Some(found) => Err(found),
        None => Ok(()),
    }
}

#[then(
    regex = r#"^the path is resolved and read as the person's widening principal act, its lines are redacted and untrusted with origin "ingested", and nothing is written to the file$"#
)]
fn read_as_act(w: &mut World) -> Result<(), String> {
    let path = paths(w).path.clone().ok_or("no step named a path")?;
    let target = fs::canonicalize(&path).map_err(|e| e.to_string())?;
    read_by_act(w, &target)?;
    if fs::read(&target).ok() == paths(w).before {
        return Ok(());
    }
    Err("the file was written".to_owned())
}

#[then(
    regex = r#"^the path is resolved to its target and read as the person's widening principal act, its lines are redacted and untrusted with origin "ingested"$"#
)]
fn read_target_as_act(w: &mut World) -> Result<(), String> {
    let path = paths(w).path.clone().ok_or("no step named a path")?;
    let target = fs::canonicalize(&path).map_err(|e| e.to_string())?;
    if target == path {
        return Err("the path is no link".to_owned());
    }
    read_by_act(w, &target)
}

#[then(
    regex = r"^the path is refused as not a regular file, nothing is read from it, and an audit entry records it$"
)]
fn refused_not_a_file(w: &mut World) -> Result<(), String> {
    if last_run(w)?.status.success() {
        return Err("parinn ingest accepted a directory".to_owned());
    }
    if refusals(
        w,
        Some("ingest"),
        "refused: named path is not a regular file",
    )? != 1
    {
        return Err("no audit entry records the refusal as not a regular file".to_owned());
    }
    nothing_read(w)
}

/// The list of checks the clone's default branch holds.
const CHECKS: &str = "fmt|cargo fmt\n";
/// What the handler audits for a setting it does not follow.
const UNFOLLOWED: &str = "worktree match unknown: a layout or setting it does not follow";
/// The tool-use ids of the planned check's call without, then with, the
/// git configuration file.
const WITHOUT: &str = "toolu_without";
const WITH: &str = "toolu_with";

/// The core's environment for a hook handler over a clone: no git
/// setting from the environment, and a hook budget the confinement's
/// trace on a loaded runner cannot outrun (NFR-02 has its own benchmark).
const CLONE_HOOK: [(&str, &str); 2] = [
    ("GIT_CONFIG_COUNT", "0"),
    ("PARINN_TEST_HOOK_BUDGET_MS", "20000"),
];

#[when(
    regex = r#"^REC-27's worktree match read of a planned check's Bash tool call, at git's own fixed place, names the path "(.+)"$"#
)]
fn git_configuration_read(w: &mut World, shown: String) -> Result<(), String> {
    let (text, _) = shown.split_once(" (").ok_or("no note on the path")?;
    let gitconfig = expand(w, text);
    let top = paths(w).top.clone().ok_or("no step made a repository")?;
    let cwd = paths(w).cwd.clone().ok_or("no step named the run's cwd")?;
    clone_listing_checks(w, &top)?;
    take_binding(w, &cwd)?;
    let planned = planned_command(w, &top)?;
    let mut files = Vec::new();
    crate::security_redaction::home_files(&top, &mut files)?;
    pre_tool_use(w, &planned, WITHOUT)?;
    let included = "[include]\n\tpath = ~/.gitconfig-more\n";
    fs::write(&gitconfig, included).map_err(|e| e.to_string())?;
    let steps = paths(w);
    steps.path = Some(gitconfig);
    steps.before = Some(included.as_bytes().to_vec());
    steps.repository = files;
    pre_tool_use(w, &planned, WITH)
}

/// Makes the run's repository at `top` a clone whose default branch
/// lists [`CHECKS`] at `.parinn/checks`.
fn clone_listing_checks(w: &World, top: &Path) -> Result<(), String> {
    fs::remove_dir_all(top.join(".git")).map_err(|e| e.to_string())?;
    fs::create_dir_all(top.join(".parinn")).map_err(|e| e.to_string())?;
    fs::write(top.join(".parinn").join("checks"), CHECKS).map_err(|e| e.to_string())?;
    for args in [
        &["init", "-q"][..],
        &["add", "."],
        &["commit", "-q", "-m", "root"],
    ] {
        crate::lane::git(w, top, args)?;
    }
    Ok(())
}

/// Runs the `SessionStart` hook handler of a harness session whose
/// worktree is `cwd`, then marks its session binding taken in the store
/// directly, as its MCP server's take would leave it; no MCP server
/// runs in this world.
fn take_binding(w: &mut World, cwd: &Path) -> Result<(), String> {
    let transcript = w.home.join(".claude/projects/p/git-configuration.jsonl");
    fs::write(&transcript, "").map_err(|e| e.to_string())?;
    let start = json!({
        "session_id": SESSION,
        "transcript_path": transcript,
        "cwd": cwd,
        "hook_event_name": "SessionStart",
        "source": "startup",
    });
    run_core_with(
        w,
        &["hook", "SessionStart"],
        Some(start.to_string().as_bytes()),
        &CLONE_HOOK,
    )?;
    rusqlite::Connection::open(home(w)?.store())
        .and_then(|c| c.execute("UPDATE hook_observations SET taken = 1", []))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The planned command of the check `fmt`, as `parinn result-receipt
/// plan` gives it, its list named as the repository at `top` does.
fn planned_command(w: &mut World, top: &Path) -> Result<String, String> {
    let list = top.join(".parinn").join("checks").display().to_string();
    run_core(
        w,
        &[
            "result-receipt",
            "plan",
            "--checks",
            &list,
            "--script",
            "scripts/check.sh",
            "--program",
            "scripts/gate.sh",
        ],
        None,
    )?;
    let plan: serde_json::Value =
        serde_json::from_slice(&last_run(w)?.stdout).map_err(|e| e.to_string())?;
    let command = plan["checks"][0]["command"]
        .as_str()
        .ok_or("plan named no command")?;
    Ok(command.replace(&list, ".parinn/checks"))
}

/// Runs the `PreToolUse` hook handler for the `Bash` call of `command`
/// whose tool-use id is `id`.
fn pre_tool_use(w: &mut World, command: &str, id: &str) -> Result<(), String> {
    let input = json!({
        "session_id": SESSION,
        "transcript_path": "/elsewhere/forged.jsonl",
        "cwd": "/elsewhere",
        "permission_mode": "default",
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Run a check"},
        "tool_use_id": id,
    });
    run_core_with(
        w,
        &["hook", "PreToolUse"],
        Some(input.to_string().as_bytes()),
        &CLONE_HOOK,
    )
}

#[then(
    regex = r#"^the file is read there and never written, the repository is not written, and the call's worktree match says "unknown" with it where it said "matches" without it$"#
)]
fn git_configuration_leaves_unknown(w: &mut World) -> Result<(), String> {
    let held = store(w)?.hook_observations().map_err(|e| e.to_string())?;
    let state = |id: &str| {
        held.iter()
            .filter_map(|h| h.observation.worktree_match.as_ref())
            .find(|m| m.tool_use_id == id)
            .map(|m| m.state)
    };
    if state(WITHOUT) != Some(store::WorktreeMatchState::Matches) {
        return Err(format!("without it the match was {:?}", state(WITHOUT)));
    }
    if state(WITH) != Some(store::WorktreeMatchState::Unknown) {
        return Err(format!("with it the match was {:?}", state(WITH)));
    }
    if refusals(w, None, UNFOLLOWED)? == 0 {
        return Err(format!("no audit entry records {UNFOLLOWED:?}"));
    }
    let steps = paths(w);
    let gitconfig = steps.path.clone().ok_or("no step named a path")?;
    if fs::read(&gitconfig).ok() != steps.before {
        return Err("the git configuration file changed".to_owned());
    }
    let (top, before) = (steps.top.clone(), steps.repository.clone());
    let mut now = Vec::new();
    crate::security_redaction::home_files(&top.ok_or("no step made a repository")?, &mut now)?;
    if now == before {
        return Ok(());
    }
    Err("a file of the repository changed, or appeared".to_owned())
}
