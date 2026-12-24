//! The fixture REC-27's steps (`record_worktree`) and REC-29's
//! (`record_ordering`) share: a clone the real `git` built, the built
//! core run under `strace`, transcript lines in Claude Code's recorded
//! shapes, and what the record holds.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use record::event::EventKind;
use record::id::WriterId;
use serde_json::{Value, json};
use testkit::transcript;

use crate::World;
use crate::lane::git;
use crate::live::store;
use crate::record::{environment, first_start, home};

/// The list of checks the default branch holds, one check.
pub(crate) const LIST: &str = "fmt|cargo fmt\n";
/// Where the list lies in the repository, and in the home's copy `make`
/// reads, so one planned command names both.
pub(crate) const LIST_PATH: &str = "ci/checks";
pub(crate) const SCRIPT: &str = "scripts/check.sh";
pub(crate) const PROGRAM: &str = "scripts/gate.sh";
/// The main harness session's id, and another's.
pub(crate) const SESSION: &str = "5e55a0de-0000-4000-8000-000000000027";
pub(crate) const OTHER: &str = "5e55a0de-0000-4000-8000-000000000029";
/// The planned check's tool-use id.
pub(crate) const CHECK: &str = "toolu_check";
/// What the tool response holds, which no worktree match may carry.
pub(crate) const RESPONSE: &str = "TOOL-RESPONSE-MARKER";
/// A subagent's agent id.
pub(crate) const AGENT: &str = "a1111111111111111";
/// The branch the worktree is on.
pub(crate) const BRANCH: &str = "rec27-topic";

/// What one core start did.
#[derive(Debug, Default)]
pub(crate) struct Ran {
    pub(crate) args: Vec<String>,
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    /// The `strace -f -y` record of its file, process and network calls.
    pub(crate) trace: String,
}

/// What the steps of REC-27 and REC-29 track.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) repo: PathBuf,
    /// The planned command of `fmt`.
    pub(crate) planned: String,
    pub(crate) commit: String,
    pub(crate) tree: String,
    /// Whether no MCP server takes the session binding.
    pub(crate) unbound_session: bool,
    /// The hook budget of each tool call hook, when a row sets one.
    pub(crate) budget_ms: Option<u64>,
    /// How long before that budget ends a worktree read stops, when a
    /// row sets one: the time left to hold the match.
    pub(crate) write_margin_ms: Option<u64>,
    /// How long `strace` holds each stat of a path in a tool call hook,
    /// when a row needs a read that takes this long a file on any machine.
    pub(crate) stat_delay_us: Option<u64>,
    pub(crate) hooks: Vec<Ran>,
    pub(crate) make: Option<Ran>,
    /// Transcript line numbers used.
    pub(crate) lines: u64,
    /// The worktree after its setup, before any hook ran.
    pub(crate) before: Vec<(PathBuf, u64, i128)>,
    /// Edits the test itself made after `before`.
    pub(crate) edited: bool,
    /// The reason each `unknown` is expected to be audited with.
    pub(crate) why: Option<&'static str>,
    /// Whether the row's call is no planned check's.
    pub(crate) no_check: bool,
    /// Whether a worktree match must name the commit and tree read.
    pub(crate) ids_required: bool,
}

pub(crate) fn state(w: &mut World) -> &mut State {
    w.section::<State>()
}

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The path of the scenario's home, symbolic links resolved, as `strace`
/// shows paths.
pub(crate) fn real_home(w: &World) -> Result<PathBuf, String> {
    fs::canonicalize(&w.home).map_err(err)
}

/// Starts the core with `args` under `strace`, in the scenario's home,
/// `input` on its stdin; `budget_ms` sets the hook budget, and with it
/// the row's write margin and stat delay.
pub(crate) fn core(
    w: &mut World,
    args: &[&str],
    input: Option<&str>,
    budget_ms: Option<u64>,
) -> Result<Ran, String> {
    let exe = testkit::core_executable()?;
    let trace = w.home.join("strace.out");
    let mut command = Command::new("strace");
    command
        .args(["-f", "-y", "--seccomp-bpf", "-qq", "-e"])
        .arg("trace=%file,%process,%net,io_uring_setup")
        .args(["-e", "signal=none"]);
    if let Some(delay) = budget_ms.and(state(w).stat_delay_us) {
        // strace's `%%stat` is every stat call, whichever one the core's
        // libc makes.
        command.args(["-e", &format!("inject=%%stat:delay_enter={delay}")]);
    }
    command.arg("-o").arg(&trace).arg(&exe).args(args);
    testkit::isolate(&mut command, &w.home)
        .env("XDG_CONFIG_HOME", w.home.join(".config"))
        .env("GIT_CONFIG_COUNT", "0");
    for name in [
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_CONFIG",
    ] {
        command.env_remove(name);
    }
    for (k, v) in environment(w) {
        command.env(k, v);
    }
    let budget = Duration::from_millis(budget_ms.unwrap_or(20_000));
    command.env(crate::record::HOOK_BUDGET, budget.as_millis().to_string());
    if let Some(margin) = budget_ms.and(state(w).write_margin_ms) {
        command.env("PARINN_TEST_HOOK_WRITE_MARGIN_MS", margin.to_string());
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A process group of its own, so a hung start is killed whole.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| format!("start strace: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.unwrap_or_default().as_bytes())
            .map_err(err)?;
    }
    let out = output_within(child, DEADLINE)?;
    Ok(Ran {
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        trace: fs::read_to_string(&trace).map_err(err)?,
    })
}

/// How long one core start may run before it counts as hung (ENG-03).
const DEADLINE: Duration = Duration::from_secs(120);

/// The output of `child`, which leads a process group, killed with all
/// it started when `deadline` passes.
fn output_within(child: Child, deadline: Duration) -> Result<Output, String> {
    let group = format!("-{}", child.id());
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(child.wait_with_output()));
    if let Ok(out) = receive.recv_timeout(deadline) {
        return out.map_err(err);
    }
    let _ = Command::new("kill").args(["-KILL", "--", &group]).status();
    Err(format!(
        "the core did not finish within {} s",
        deadline.as_secs()
    ))
}

/// Runs the hook handler `hook` on `input` and keeps what it did.
pub(crate) fn hook(w: &mut World, name: &str, input: &Value) -> Result<(), String> {
    let budget = state(w).budget_ms.filter(|_| name.contains("ToolUse"));
    let ran = core(w, &["hook", name], Some(&input.to_string()), budget)?;
    state(w).hooks.push(ran);
    Ok(())
}

/// The transcript of harness session `session`, or of its subagent
/// `agent`.
pub(crate) fn transcript_of(w: &World, session: &str, agent: Option<&str>) -> PathBuf {
    let dir = w.home.join(".claude/projects/-w-app");
    match agent {
        None => dir.join(format!("{session}.jsonl")),
        Some(agent) => dir
            .join(session)
            .join("subagents")
            .join(format!("agent-{agent}.jsonl")),
    }
}

/// Appends `line` to the transcript of `session`, or of its subagent.
pub(crate) fn append(
    w: &World,
    session: &str,
    agent: Option<&str>,
    line: &Value,
) -> Result<(), String> {
    let path = transcript_of(w, session, agent);
    fs::create_dir_all(path.parent().ok_or("no parent")?).map_err(err)?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(err)?;
    writeln!(file, "{line}").map_err(err)
}

/// A recorded line made `session`'s, or its subagent `agent`'s, at the
/// transcript time `at`, with a `uuid` of its own.
pub(crate) fn owned(
    w: &mut World,
    mut line: Value,
    session: &str,
    agent: Option<&str>,
    at: &str,
) -> Value {
    state(w).lines += 1;
    line["sessionId"] = json!(session);
    line["uuid"] = json!(transcript::uuid(state(w).lines + 0x2700));
    line["timestamp"] = json!(at);
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
    } else if let Some(object) = line.as_object_mut() {
        object.remove("agentId");
        object.insert("isSidechain".to_owned(), json!(false));
    }
    line
}

/// The transcript time of the check's own lines.
pub(crate) const AT_CHECK: &str = "2026-12-05T10:00:00.000Z";
/// A transcript time before the check's.
pub(crate) const EARLIER: &str = "2000-01-01T00:00:00.000Z";

/// The recorded lines of a `Bash` call of `command` with tool-use id
/// `id`, and of its result.
pub(crate) fn bash_lines(
    w: &mut World,
    session: &str,
    agent: Option<&str>,
    id: &str,
    command: &str,
    at: &str,
) -> Result<(Value, Value), String> {
    let mut pair = transcript::pair(1, RESPONSE)?;
    pair[0]["message"]["content"][0]["id"] = json!(id);
    pair[0]["message"]["content"][0]["input"]["command"] = json!(command);
    pair[1]["message"]["content"][0]["tool_use_id"] = json!(id);
    let result = pair.pop().ok_or("no result")?;
    let call = pair.pop().ok_or("no call")?;
    Ok((
        owned(w, call, session, agent, at),
        owned(w, result, session, agent, at),
    ))
}

/// The lines Claude Code 2.1.337 recorded in `file` under
/// `transcripts/projects`.
pub(crate) fn recorded_337(dir: &str, subagent: bool) -> Result<Vec<Value>, String> {
    let root = testkit::repo_root()
        .join("testdata/claude-code/2.1.337/transcripts/projects")
        .join(dir);
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    let path = files
        .into_iter()
        .find(|p| {
            p.extension().is_some_and(|e| e == "jsonl")
                && p.components().any(|c| c.as_os_str() == "subagents") == subagent
        })
        .ok_or_else(|| format!("no recorded transcript in {dir}"))?;
    fs::read_to_string(path)
        .map_err(err)?
        .lines()
        .map(|l| serde_json::from_str(l).map_err(err))
        .collect()
}

pub(crate) fn collect(dir: &Path, into: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(err)? {
        let path = entry.map_err(err)?.path();
        if path.is_dir() {
            collect(&path, into)?;
        } else {
            into.push(path);
        }
    }
    Ok(())
}

/// The recorded `Agent` call and its result, as `id` and naming the
/// subagent `agent`.
pub(crate) fn agent_lines(
    w: &mut World,
    session: &str,
    by: Option<&str>,
    id: &str,
    agent: &str,
    at: &str,
) -> Result<(Value, Value), String> {
    let lines = recorded_337("-w-subagent-default", false)?;
    let block =
        |l: &Value, key: &str, want: &str| l["message"]["content"][0][key].as_str() == Some(want);
    let mut call = lines
        .iter()
        .find(|l| l["type"] == "assistant" && block(l, "name", "Agent"))
        .cloned()
        .ok_or("no recorded Agent call")?;
    let made = call["message"]["content"][0]["id"].clone();
    let mut result = lines
        .iter()
        .find(|l| l["type"] == "user" && l["message"]["content"][0]["tool_use_id"] == made)
        .cloned()
        .ok_or("no recorded Agent result")?;
    call["message"]["content"][0]["id"] = json!(id);
    result["message"]["content"][0]["tool_use_id"] = json!(id);
    result["toolUseResult"]["agentId"] = json!(agent);
    Ok((
        owned(w, call, session, by, at),
        owned(w, result, session, by, at),
    ))
}

/// The recorded `Bash` call run in the background, its result, and the
/// background-end line that ends it, as `id`.
pub(crate) fn background_lines(
    w: &mut World,
    session: &str,
    agent: Option<&str>,
    id: &str,
    at: &str,
) -> Result<(Value, Value, Value), String> {
    let lines = recorded_337("-w-bg-bash-end", false)?;
    let call = lines
        .iter()
        .find(|l| {
            l["type"] == "assistant"
                && l["message"]["content"][0]["input"]["run_in_background"] == json!(true)
        })
        .cloned()
        .ok_or("no recorded background call")?;
    let recorded = call["message"]["content"][0]["id"]
        .as_str()
        .ok_or("no id")?
        .to_owned();
    let find = |user: bool| {
        lines
            .iter()
            .find(|l| {
                l["type"] == "user"
                    && if user {
                        l["origin"]["kind"] == "task-notification"
                    } else {
                        l["message"]["content"][0]["tool_use_id"] == json!(recorded)
                    }
            })
            .cloned()
            .ok_or("no recorded background line")
    };
    let (result, end) = (find(false)?, find(true)?);
    let renamed = |line: Value| -> Result<Value, String> {
        serde_json::from_str(&line.to_string().replace(&recorded, id)).map_err(err)
    };
    let (call, result, end) = (renamed(call)?, renamed(result)?, renamed(end)?);
    Ok((
        owned(w, call, session, agent, at),
        owned(w, result, session, agent, at),
        owned(w, end, session, agent, at),
    ))
}

/// The hook input of `event` for a `Bash` call of `command`, in
/// Claude Code's recorded shape; its `cwd` names a directory the handler
/// must not read.
pub(crate) fn call_input(
    event: &str,
    session: &str,
    id: &str,
    command: &str,
    agent: Option<&str>,
    background: bool,
) -> Value {
    let mut input = json!({
        "session_id": session,
        "transcript_path": "/elsewhere/forged.jsonl",
        "cwd": "/elsewhere",
        "permission_mode": "default",
        "hook_event_name": event,
        "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Run a check"},
        "tool_use_id": id,
    });
    if let Some(agent) = agent {
        input["agent_id"] = json!(agent);
    }
    if background {
        input["tool_input"]["run_in_background"] = json!(true);
    }
    if event == "PostToolUse" {
        input["tool_response"] = json!({"stdout": RESPONSE, "stderr": "",
            "interrupted": false, "isImage": false, "noOutputExpected": false});
        input["duration_ms"] = json!(28);
    }
    input
}

/// Runs `SessionStart` of `session` with `cwd` as its worktree, and, when
/// `taken`, takes its session binding in the store directly, as its MCP
/// server's take would leave it.
pub(crate) fn start_session(
    w: &mut World,
    session: &str,
    cwd: &Path,
    source: &str,
    taken: bool,
) -> Result<(), String> {
    let path = transcript_of(w, session, None);
    fs::create_dir_all(path.parent().ok_or("no parent")?).map_err(err)?;
    if !path.exists() {
        fs::write(&path, "").map_err(err)?;
    }
    let input = json!({
        "session_id": session,
        "transcript_path": path,
        "cwd": cwd,
        "hook_event_name": "SessionStart",
        "source": source,
    });
    hook(w, "SessionStart", &input)?;
    if taken {
        rusqlite::Connection::open(home(w)?.store())
            .and_then(|c| {
                c.execute(
                    "UPDATE hook_observations SET taken = 1 WHERE harness_session = ?1",
                    [session],
                )
            })
            .map_err(err)?;
    }
    Ok(())
}

pub(crate) fn end_session(w: &mut World, session: &str) -> Result<(), String> {
    let input = json!({
        "session_id": session,
        "transcript_path": transcript_of(w, session, None),
        "cwd": state(w).repo,
        "hook_event_name": "SessionEnd",
        "reason": "clear",
    });
    hook(w, "SessionEnd", &input)
}

/// Makes a clone at `dir` whose default branch holds [`LIST`] at
/// [`LIST_PATH`] and whose `.gitignore` ignores `target/`, on a branch of
/// its own.
pub(crate) fn clone(w: &World, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir.join("ci")).map_err(err)?;
    fs::create_dir_all(dir.join("src")).map_err(err)?;
    fs::write(dir.join(LIST_PATH), LIST).map_err(err)?;
    fs::write(dir.join(".gitignore"), "target/\n").map_err(err)?;
    fs::write(dir.join("src/lib.rs"), "pub fn f() {}\n").map_err(err)?;
    git(w, dir, &["init", "-q"])?;
    git(w, dir, &["add", "-A"])?;
    git(w, dir, &["commit", "-q", "-m", "first"])?;
    git(w, dir, &["checkout", "-q", "-b", BRANCH])?;
    Ok(())
}

/// The command `parinn result-receipt plan` gives for `check` of the
/// list `list`, written at the home's [`LIST_PATH`].
pub(crate) fn planned(w: &mut World, list: &str, check: &str) -> Result<String, String> {
    let copy = w.home.join(LIST_PATH);
    fs::create_dir_all(copy.parent().ok_or("no parent")?).map_err(err)?;
    fs::write(&copy, list).map_err(err)?;
    let ran = core(
        w,
        &[
            "result-receipt",
            "plan",
            "--checks",
            LIST_PATH,
            "--script",
            SCRIPT,
            "--program",
            PROGRAM,
        ],
        None,
        None,
    )?;
    let plan: Value = serde_json::from_str(&ran.stdout).map_err(err)?;
    let found = plan["checks"]
        .as_array()
        .and_then(|c| c.iter().find(|c| c["name"] == check))
        .and_then(|c| c["command"].as_str());
    Ok(found.ok_or("plan named no such check")?.to_owned())
}

/// A clone with its list, the planned command of `fmt`, the commit and
/// tree it is at, in a home whose node has started.
pub(crate) fn setup(w: &mut World) -> Result<(), String> {
    first_start(w)?;
    let repo = w.home.join("w").join("app");
    clone(w, &repo)?;
    let planned = planned(w, LIST, "fmt")?;
    let steps = state(w);
    steps.repo = repo;
    steps.planned = planned;
    head(w)
}

/// Reads the commit and tree checked out.
pub(crate) fn head(w: &mut World) -> Result<(), String> {
    let repo = state(w).repo.clone();
    let commit = git(w, &repo, &["rev-parse", "HEAD"])?;
    let tree = git(w, &repo, &["rev-parse", "HEAD^{tree}"])?;
    let steps = state(w);
    steps.commit = commit;
    steps.tree = tree;
    Ok(())
}

/// Runs `parinn result-receipt make` on the checked-out commit.
pub(crate) fn make(w: &mut World) -> Result<(), String> {
    let (commit, tree) = (state(w).commit.clone(), state(w).tree.clone());
    let ran = core(
        w,
        &[
            "result-receipt",
            "make",
            "--checks",
            LIST_PATH,
            "--commit",
            &commit,
            "--tree",
            &tree,
            "--script",
            SCRIPT,
            "--program",
            PROGRAM,
        ],
        None,
        None,
    )?;
    if ran.code != Some(0) {
        return Err(format!("make exited {:?}: {}", ran.code, ran.stderr));
    }
    state(w).make = Some(ran);
    Ok(())
}

/// The receipt's result for `fmt`, none when it holds none.
pub(crate) fn fmt_result(w: &mut World) -> Result<Option<Value>, String> {
    let ran = state(w).make.as_ref().ok_or("make did not run")?;
    let receipt: Value = serde_json::from_str(&ran.stdout).map_err(err)?;
    let results = receipt["body"]["results"]
        .as_array()
        .ok_or("the receipt holds no results")?;
    Ok(results.iter().find(|r| r["name"] == "fmt").cloned())
}

/// Fails unless the receipt binds `fmt`'s result as `tree` says.
pub(crate) fn tree_is(w: &mut World, tree: &str) -> Result<(), String> {
    let found = fmt_result(w)?;
    let want = state(w).tree.clone();
    let stderr = state(w).make.as_ref().map(|m| m.stderr.clone());
    let got = found
        .as_ref()
        .map(|r| (r["tree"].clone(), r["evidence_class"].clone()));
    let right = match tree {
        "bound to the commit's tree" => got == Some((json!(want), json!("own check"))),
        "\"unbound\"" => got == Some((json!("unbound"), json!("claim"))),
        "none, as it is no planned check's" => got.is_none(),
        other => return Err(format!("unknown tree {other}")),
    };
    if right {
        return Ok(());
    }
    Err(format!(
        "the result is {got:?}, want {tree}; make said {stderr:?}"
    ))
}

/// The content of every structural hook observation the record holds,
/// with the writer of the log it is in.
pub(crate) fn observations(w: &World) -> Result<Vec<(WriterId, Value)>, String> {
    let store = store(w)?;
    let mut found = Vec::new();
    for writer in store.writers().map_err(err)? {
        for event in store.log(writer).map_err(err)? {
            if event.link.header.kind == EventKind::HookObservation
                && let Some(content) = event.content
            {
                found.push((writer, content));
            }
        }
    }
    Ok(found)
}

/// The worktree matches the record holds for the check's tool-use id, on
/// `side`.
pub(crate) fn matches(w: &World, id: &str, side: &str) -> Result<Vec<Value>, String> {
    Ok(observations(w)?
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| c["tool_use_id"] == id && c["side"] == side)
        .collect())
}

/// Every file of the worktree, by path, length and modification time,
/// but none under `target/`, which a row may write.
pub(crate) fn listing(dir: &Path) -> Result<Vec<(PathBuf, u64, i128)>, String> {
    let mut found = Vec::new();
    let mut files = Vec::new();
    collect(dir, &mut files)?;
    for path in files {
        let meta = fs::symlink_metadata(&path).map_err(err)?;
        let modified = meta
            .modified()
            .map_err(err)?
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(err)?
            .as_nanos();
        found.push((path, meta.len(), i128::try_from(modified).map_err(err)?));
    }
    found.sort();
    Ok(found)
}
