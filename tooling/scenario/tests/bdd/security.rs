//! The steps of SRS §6, security (SEC). `@SEC-02` and `@SEC-03` are
//! bound: the core refuses a home, or a file in it, that another OS user
//! can reach or owns, and a home bound to another home id, before it
//! opens any store file. `@SEC-05` is bound: a hook input past 1 MiB or
//! nested past depth 64 is refused and audited, a transcript line longer
//! than 8 MiB is streamed to the payload store without being kept whole in
//! memory, and the redaction scan limit's marker stands for a string in it
//! of more matches than are held, or that a rule reads again and again.
//!
//! A path goes to another OS user directly when the scenarios run as
//! root, else through `sudo -n`, as CI's runner allows; each is given
//! back before the step that compares the home, and again when the
//! scenario ends, so its home can be removed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use cucumber::{given, then, when};
use record::digest::Digest;
use serde_json::{Value, json};
use testkit::boundary::{Component, Confinement};

use crate::World;
use crate::live;
use crate::record::{
    environment, first_start, home, last_run, run_core, run_program_with, run_release_core, set_env,
};
use crate::record_hooks::{session_path, session_start};
use crate::record_transcript::{recorded_call, transcript_events};

/// What the security steps track.
#[derive(Debug, Default)]
pub struct SecuritySteps {
    /// SEC-14: the payload files the run left before the purge.
    payloads: Vec<PathBuf>,
    /// Every file and directory in the home, with its content and
    /// modification time, as it stood before the command ran.
    before: Option<Snapshot>,
    /// The path a step made one the core must refuse, and the words of
    /// the problem its error must name.
    refused: Option<(PathBuf, String)>,
    given: Given,
    /// The transcript a step wrote with a long line.
    long: Option<PathBuf>,
}

type Snapshot = BTreeMap<PathBuf, (Vec<u8>, Option<SystemTime>)>;

fn sec(w: &mut World) -> &mut SecuritySteps {
    w.section::<SecuritySteps>()
}

/// The paths a step gave another OS user, each with the OS user it
/// belonged to; dropping it gives them back.
#[derive(Debug, Default)]
struct Given(Vec<(PathBuf, u32)>);

impl Given {
    /// Gives every path back to the OS user it belonged to.
    fn give_back(&mut self) -> Result<(), String> {
        for (path, uid) in self.0.drain(..).rev() {
            give(&path, uid)?;
        }
        Ok(())
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        // A path left with another OS user is the temporary
        // directory's to clean; the scenario's outcome stands.
        let _ = self.give_back();
    }
}

/// The OS user that owns `path`.
fn owner(path: &Path) -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path)
        .map(|m| m.uid())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Gives `path` to the OS user `uid`: directly as root, else through
/// `sudo -n`.
pub(crate) fn give(path: &Path, uid: u32) -> Result<(), String> {
    if running_as_root()? {
        return std::os::unix::fs::chown(path, Some(uid), None)
            .map_err(|e| format!("chown {}: {e}", path.display()));
    }
    let status = Command::new("sudo")
        .args(["-n", "chown", &uid.to_string()])
        .arg(path)
        .status()
        .map_err(|e| format!("sudo -n chown {}: {e}", path.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "sudo -n chown {} exited {status}: the step needs root or sudo without a password",
            path.display()
        ))
    }
}

/// Whether the scenarios run as root: a file they make belongs to UID 0.
fn running_as_root() -> Result<bool, String> {
    Ok(current_uid()? == 0)
}

/// The OS user the scenarios run as: the owner of a file made now.
fn current_uid() -> Result<u32, String> {
    let dir = testkit::TempDir::new().map_err(|e| e.to_string())?;
    owner(dir.path())
}

/// Every file and directory under `root`, with its content and
/// modification time; nothing when `root` does not exist.
fn snapshot(root: &Path) -> Result<Snapshot, String> {
    let mut out = BTreeMap::new();
    if !root.exists() {
        return Ok(out);
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let listing = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for item in listing {
            let path = item.map_err(|e| e.to_string())?.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            let content = if meta.is_dir() {
                pending.push(path.clone());
                Vec::new()
            } else {
                fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?
            };
            out.insert(path, (content, meta.modified().ok()));
        }
    }
    Ok(out)
}

#[given(
    regex = r#"^the store path "(PARINN_HOME|store database|payload store)" has mode "([0-7]{4})" and belongs to the OS user "(running UID|another UID)"$"#
)]
fn store_path(w: &mut World, which: String, mode: String, user: String) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let home = first_start(w)?;
    // A payload, as the payload store keeps one (§8.1).
    let payloads = home.root().join("payloads");
    let mut builder = fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&payloads).map_err(|e| e.to_string())?;
    let payload = payloads.join(Digest::of(&[b"a payload"]).to_hex());
    fs::write(&payload, "a payload").map_err(|e| e.to_string())?;
    fs::set_permissions(&payload, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;

    let path = match which.as_str() {
        "PARINN_HOME" => home.root().to_path_buf(),
        "store database" => home.store(),
        _ => payload,
    };
    let bits = u32::from_str_radix(&mode, 8).map_err(|e| e.to_string())?;
    fs::set_permissions(&path, fs::Permissions::from_mode(bits)).map_err(|e| e.to_string())?;
    sec(w).before = Some(snapshot(home.root())?);
    let problem = if user == "another UID" {
        let mine = owner(&path)?;
        // nobody, unless that is who the scenarios run as.
        let other = if mine == 65_534 { 65_533 } else { 65_534 };
        give(&path, other)?;
        sec(w).given.0.push((path.clone(), mine));
        "belongs to UID ".to_owned()
    } else {
        format!("mode {mode}")
    };
    sec(w).refused = Some((path, problem));
    Ok(())
}

#[given(regex = r#"^the home is configured with home id "([^"]+)"$"#)]
fn configured_home_id(w: &mut World, id: String) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let home = home(w)?;
    home.create().map_err(|e| e.to_string())?;
    let binding = home.binding();
    fs::write(&binding, serde_json::json!({"id": id}).to_string()).map_err(|e| e.to_string())?;
    fs::set_permissions(&binding, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    sec(w).before = Some(snapshot(home.root())?);
    Ok(())
}

#[given(regex = r#"^the environment supplies home id "([^"]+)"$"#)]
fn supplied_home_id(w: &mut World, id: String) {
    set_env(w, "PARINN_HOME_ID", &id);
}

#[then(regex = r#"^the error names "([^"]+)" and the permission problem$"#)]
fn names_path_and_problem(w: &mut World, which: String) -> Result<(), String> {
    let (path, problem) = sec(w)
        .refused
        .clone()
        .ok_or("no step made a path the core must refuse")?;
    let err = String::from_utf8_lossy(&last_run(w)?.stderr).into_owned();
    let named = format!("{}: ", path.display());
    if err.contains(&named) && err.contains(&problem) {
        return Ok(());
    }
    Err(format!(
        "the error does not name {which} ({}) and \"{problem}\": {}",
        path.display(),
        err.trim()
    ))
}

#[then(regex = r"^the error states that the home id does not match$")]
fn home_id_mismatch(w: &mut World) -> Result<(), String> {
    let err = String::from_utf8_lossy(&last_run(w)?.stderr).into_owned();
    if err.contains("home id") && err.contains("does not match") {
        return Ok(());
    }
    Err(format!(
        "the error does not state that the home id does not match: {}",
        err.trim()
    ))
}

/// The home as it stands is the home as it stood before the command:
/// no store file was made, written or removed. Whatever a step gave
/// another OS user is given back first, so the home can be read.
#[then(regex = r"^no store file is opened( for writing)?$")]
fn no_store_file_opened(w: &mut World) -> Result<(), String> {
    sec(w).given.give_back()?;
    let root = home(w)?.root().to_path_buf();
    let before = sec(w)
        .before
        .take()
        .ok_or("no step took the home's state before the command")?;
    let after = snapshot(&root)?;
    if after == before {
        return Ok(());
    }
    let changed: Vec<String> = before
        .keys()
        .chain(after.keys())
        .filter(|p| before.get(*p) != after.get(*p))
        .map(|p| p.display().to_string())
        .collect();
    Err(format!(
        "the command changed the home: {}",
        changed.join(", ")
    ))
}

/// A hook input that is `bytes` long: a JSON object with one string.
fn hook_input_of(bytes: usize) -> Vec<u8> {
    let mut input = b"{\"prompt\":\"".to_vec();
    input.resize(bytes - 2, b'x');
    input.extend_from_slice(b"\"}");
    input
}

/// An access key, as the long line holds it many times over.
const ACCESS_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// A line of the long private key's body.
const KEY_BODY: &str = "KEYMATERIALKEYMATERIAL\n";

/// What the long line's filler repeats, and how often.
const FILLER: &str = "a-long-line ";
const FILLERS: usize = 1024 * 5461;

/// The harness session the long line's transcript names, and the one its
/// live copy does: as many bytes, so the copy's line is as long.
const LINE_HARNESS_SESSION: &str = "sec05-long";
const LIVE_HARNESS_SESSION: &str = "sec05-live";

/// The longest line, its newline included, the core may hold whole.
const HELD_WHOLE_BYTES: usize = 8 << 20;

/// The address space, in KiB, `parinn ingest` and the MCP server each get
/// for the long line: half as much again as they take a chunk at a time.
/// It is less than [`long_output`]'s line is long, so neither can hold that
/// one even once, and less than either takes to record a line of
/// [`HELD_WHOLE_BYTES`], which it does hold whole.
const ADDRESS_SPACE_KIB: u64 = 72 * 1024;

/// A redaction pattern the principal defined, whose match in the long
/// line starts and ends further apart than any chunk.
const FAR_PATTERN: &str = r"vault-open[\s\S]*?vault-close";

/// The text the long transcript line's tool result holds: past 64 MiB,
/// many windows and far past the payload threshold, with an access key
/// every 64 KiB and, each longer than any chunk, so it straddles their
/// boundaries, a private key, a JSON web token and a match of
/// [`FAR_PATTERN`].
fn long_output() -> String {
    let piece = FILLER.repeat(FILLERS / 1024);
    let mut text = String::with_capacity(85 << 20);
    for n in 0..1024 {
        text.push_str(&piece);
        text.push_str(ACCESS_KEY);
        text.push(' ');
        if n == 512 {
            text.push_str(concat!("\n-----BEGIN ", "PRIVATE KEY-----\n"));
            text.push_str(&KEY_BODY.repeat((8 << 20) / KEY_BODY.len()));
            text.push_str(concat!("-----END ", "PRIVATE KEY-----\n"));
        }
        if n == 256 {
            text.push_str("eyJhbGciOiJ9.eyJ");
            text.push_str(&KEY_BODY.trim_end().repeat((6 << 20) / KEY_BODY.len()));
            text.push_str(".KEYMATERIALSIGNATURE ");
        }
        if n == 768 {
            text.push_str("vault-open KEYMATERIAL ");
            text.push_str(&"between ".repeat((6 << 20) / 8));
            text.push_str("KEYMATERIAL vault-close ");
        }
    }
    text
}

/// The text of the shortest line that is streamed, a byte longer than
/// [`HELD_WHOLE_BYTES`]: the filler, with an access key every 64 KiB.
fn shortest_output() -> Result<String, String> {
    let [_, bare] = long_lines("")?;
    let piece = format!("{}{ACCESS_KEY} ", FILLER.repeat(FILLERS / 1024));
    let mut text = piece.repeat(HELD_WHOLE_BYTES / piece.len() + 1);
    text.truncate(HELD_WHOLE_BYTES + 1 - bare.len());
    Ok(text)
}

/// A string too long to be held whole, of one secret more than redaction
/// holds the matches of.
fn crowded_output() -> String {
    format!("{ACCESS_KEY} and a word ").repeat(262_145)
}

/// A redaction pattern the principal defined that reads to the end of the
/// text for what closes each opening.
const UNCLOSED_PATTERN: &str = r"door-open([\s\S]*door-close)?";

/// A string too long to be held whole of nine openings and no close, each
/// of which [`UNCLOSED_PATTERN`] reads the rest of it again for.
fn unclosed_output() -> String {
    let rest = FILLER.repeat((9 << 20) / FILLER.len());
    format!("{}{rest}", "door-open ".repeat(9))
}

/// The two lines of the long line's transcript: a Bash tool call, and its
/// tool result, whose content is `output` and which holds one access key in
/// what the harness keeps of it beside that.
fn long_lines(output: &str) -> Result<[String; 2], String> {
    let (mut call, mut result) = recorded_call("Bash")?;
    call["sessionId"] = json!(LINE_HARNESS_SESSION);
    result["sessionId"] = json!(LINE_HARNESS_SESSION);
    result["message"]["content"][0]["content"] = json!(output);
    result["toolUseResult"] = json!(format!("Error: {ACCESS_KEY}"));
    Ok([format!("{call}\n"), format!("{result}\n")])
}

/// Writes the transcript whose long line's content is `output`. Returns the
/// hook input naming it.
fn long_line_input(w: &mut World, hook: &str, output: &str) -> Result<Vec<u8>, String> {
    let patterns =
        format!("[redaction]\nextra_patterns = [{FAR_PATTERN:?}, {UNCLOSED_PATTERN:?}]\n");
    crate::administration::configure(w, &patterns)?;
    let dir = w.home.join(".claude").join("projects").join("-w-long");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("long.jsonl");
    fs::write(&path, long_lines(output)?.concat()).map_err(|e| e.to_string())?;
    let input = json!({
        "hook_event_name": hook,
        "session_id": "long",
        "transcript_path": path.display().to_string(),
        "prompt": "go on",
    });
    sec(w).long = Some(path);
    Ok(input.to_string().into_bytes())
}

/// `@SEC-05`: the hook runs with an oversized or deeply nested hook
/// input, or one naming a transcript with a long line.
#[when(
    regex = r#"^the hook "([A-Za-z]+)" runs with (stdin of 1 MiB plus one byte|a JSON object nested 65 levels deep|the path of a transcript with a line of 8 MiB plus one byte, its newline included|the path of a transcript with a line longer than 8 MiB(?: that holds a string longer than 6 MiB (?:of 262,145 secrets|that a redaction rule reads again nine times))?)$"#
)]
fn hook_runs_with(w: &mut World, hook: String, input: String) -> Result<(), String> {
    let input = if input.starts_with("stdin") {
        hook_input_of((1 << 20) + 1)
    } else if input.starts_with("a JSON") {
        format!("{}1{}", "{\"a\":".repeat(65), "}".repeat(65)).into_bytes()
    } else {
        let output = if input.ends_with("secrets") {
            crowded_output()
        } else if input.ends_with("nine times") {
            unclosed_output()
        } else if input.ends_with("newline included") {
            shortest_output()?
        } else {
            long_output()
        };
        long_line_input(w, &hook, &output)?
    };
    run_core(w, &["hook", &hook], Some(&input))
}

/// The release build of the core as a program that starts it with the
/// long line's address space, its allocator held to one arena, so a
/// server's threads reserve none of it for arenas of their own; what it
/// says on stderr is kept for [`said_by`].
fn limited_core(w: &World) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;

    let core = testkit::release_core_executable()?;
    let path = w.home.join("limited-core");
    let script = format!(
        "#!/bin/sh\nulimit -v {ADDRESS_SPACE_KIB} || exit 125\nMALLOC_ARENA_MAX=1 exec '{}' \"$@\" 2>>'{}'\n",
        core.display(),
        path.with_extension("stderr").display()
    );
    fs::write(&path, script).map_err(|e| e.to_string())?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    Ok(path)
}

/// What the core the program `limited` starts said on stderr, such as
/// that an allocation failed.
fn said_by(limited: &Path) -> String {
    let said = fs::read_to_string(limited.with_extension("stderr")).unwrap_or_default();
    format!("the core said {:?}", said.trim())
}

/// What the audit log holds, such as that a hook handler ran past its
/// hook budget.
fn audit_log(w: &World) -> Result<String, String> {
    let entries = audit::log::Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    let said: Vec<String> = entries
        .iter()
        .map(|e| format!("{} {}: {}", e.kind, e.operation, e.detail))
        .collect();
    Ok(format!("the audit log holds {said:?}"))
}

/// Whether the store holds a session binding of the harness session
/// `session`, taken or not.
fn binding_held(w: &World, session: &str) -> Result<bool, String> {
    if !home(w)?.store().exists() {
        return Ok(false);
    }
    Ok(live::store(w)?
        .hook_observations()
        .map_err(|e| e.to_string())?
        .iter()
        .any(|h| h.observation.hook == "SessionStart" && h.observation.harness_session == session))
}

/// Has the MCP server of a harness session, with too little address
/// space to hold the long line, record it as it follows the harness
/// session's transcript, which holds what `long` does.
fn captured_live(w: &mut World, core: &Path, long: &str) -> Result<(), String> {
    let path = session_path(w, LIVE_HARNESS_SESSION)?;
    let live = long.replace(LINE_HARNESS_SESSION, LIVE_HARNESS_SESSION);
    fs::write(&path, live).map_err(|e| e.to_string())?;
    let env = environment(w);
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut harness = live::Harness::start(&w.home, core, true, &env)?;
    let started = session_start(w, LIVE_HARNESS_SESSION, "startup")?;
    // The release build keeps its own hook budget, which a loaded machine
    // may exceed: the hook then answers empty and holds no session binding
    // (I9). This step does not test that budget, so it runs the hook again.
    live::wait_until("a SessionStart hook to hold its session binding", || {
        harness.hook("SessionStart", &started)?;
        binding_held(w, LIVE_HARNESS_SESSION)
    })
    .and_then(|()| {
        live::wait_until("the MCP server to record the long line", || {
            Ok(home(w)?.store().exists() && live::lines_read(w, &path)? == 2)
        })
    })
    .map_err(|e| {
        format!(
            "{e}: {}; {}",
            said_by(core),
            audit_log(w).unwrap_or_else(|e| e)
        )
    })?;
    harness.stop()
}

/// Fails unless the core `limited` starts runs out of its address space
/// over the transcript `long` with its line a byte shorter, in a home of its
/// own. That line is one the core holds whole, so the address space tells a
/// line that is streamed from one that is not.
fn line_held_whole_takes_more(w: &mut World, limited: &Path, long: &str) -> Result<(), String> {
    let home = w.home.join("held-whole");
    let dir = home.join(".claude").join("projects").join("-w-long");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("long.jsonl");
    fs::write(&path, long.replacen(FILLER, &FILLER[1..], 1)).map_err(|e| e.to_string())?;
    let path = path.display().to_string();
    let env = environment(w);
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let core = Confinement::of(Component::Core).map_err(|e| e.to_string())?;
    let out = core
        .run_in(limited, &["ingest", "--path", &path], &home, &env, None)
        .map_err(|e| e.to_string())?;
    let said = said_by(limited);
    if !out.status.success() && said.contains("memory allocation") {
        return Ok(());
    }
    Err(format!(
        "{ADDRESS_SPACE_KIB} KiB of address space do not show whether a line is held whole: \
         ingest of one of {HELD_WHOLE_BYTES} bytes exited {}: {said}",
        out.status
    ))
}

/// `@SEC-05`: the MCP server's live capture, then `parinn ingest`, each
/// record the long line with less address space than holding it whole takes,
/// so each fails unless the line is streamed. The release build runs, whose
/// memory is what users' is.
#[then(
    regex = r"^live ingest and `parinn ingest` each stream the line to the payload store without keeping it whole in memory$"
)]
fn long_line_streamed(w: &mut World) -> Result<(), String> {
    let path = sec(w).long.clone().ok_or("no step wrote a long line")?;
    let long = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let limited = limited_core(w)?;
    captured_live(w, &limited, &long)?;
    let path = path.display().to_string();
    run_program_with(w, &limited, &["ingest", "--path", &path], None, &[])?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "ingest within {ADDRESS_SPACE_KIB} KiB of address space exited {}: {}",
            out.status,
            said_by(&limited)
        ));
    }
    let secrets = [ACCESS_KEY.as_bytes().to_vec(), b"KEYMATERIAL".to_vec()];
    if let Some(found) = crate::security_redaction::found_in_home(w, &secrets)? {
        return Err(found);
    }
    let fillers = long.matches(FILLER).count();
    let whole = transcript_events(w)?
        .into_iter()
        .filter(|(_, e)| {
            e.payload.is_some()
                && e.content
                    .as_ref()
                    .and_then(|c| c["text"].as_str())
                    .is_some_and(|t| t.matches(FILLER).count() == fillers)
        })
        .count();
    if whole != 2 {
        return Err(format!(
            "{whole} events hold the whole line through the payload store, not the live one and the ingested one"
        ));
    }
    // A line shorter than that address space could be held in it, unless
    // the core runs out of it holding one whole.
    if long.len() as u64 <= ADDRESS_SPACE_KIB * 1024 {
        line_held_whole_takes_more(w, &limited, &long)?;
    }
    Ok(())
}

/// `@SEC-05`: `parinn ingest` records the line with a marker for the string
/// that reaches the redaction scan limit, and the rest of it as ever.
#[then(
    regex = r#"^`parinn ingest` records the redaction scan limit's marker for that string alone, counted as "([^"]+)"$"#
)]
fn limited_string_replaced(w: &mut World, counter: String) -> Result<(), String> {
    let path = sec(w).long.clone().ok_or("no step wrote a long line")?;
    run_release_core(w, &["ingest", "--path", &path.display().to_string()], None)?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "ingest exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let line = transcript_events(w)?
        .iter()
        .filter_map(|(_, e)| serde_json::from_str(e.content.as_ref()?["text"].as_str()?).ok())
        .find(|line: &Value| line["type"] == "user")
        .ok_or("no event holds the tool result")?;
    let (_, mut expected) = recorded_call("Bash")?;
    expected["sessionId"] = json!(LINE_HARNESS_SESSION);
    expected["message"]["content"][0]["content"] = json!(redaction::SCAN_LIMIT_MARKER);
    expected["toolUseResult"] = json!("Error: [REDACTED:aws_access_key]");
    if line != expected {
        return Err(format!("the line is recorded as {line}"));
    }
    let entries = audit::log::Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    let counted = entries
        .iter()
        .filter(|e| e.counter.as_deref() == Some(counter.as_str()))
        .count();
    if counted == 1 {
        return Ok(());
    }
    Err(format!("{counted} audit entries count {counter}"))
}

#[then(regex = r"^the hook handler exits 0 with no injection$")]
fn hook_exits_0_with_no_injection(w: &mut World) -> Result<(), String> {
    let out = last_run(w)?;
    if out.status.success() && out.stdout.is_empty() && out.stderr.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the hook exited {} with stdout {:?} and stderr {:?}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

/// The events SEC-14's run holds.
const PAGES: usize = 3;

#[given(
    regex = r#"^a run "([^"]+)" with events containing the marker "([^"]+)" and payload files$"#
)]
fn run_with_marker(w: &mut World, name: String, marker: String) -> Result<(), String> {
    let dir = w.home.join(".claude").join("projects").join("-w-app");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{name}.jsonl"));
    // Past the payload threshold, so each line's content is a file.
    let text: String = (0..PAGES)
        .map(|n| {
            let content = format!("{marker} {n} {}", "word ".repeat(4_000));
            let line = json!({"type": "user", "sessionId": name,
                "message": {"role": "user", "content": content}});
            format!("{line}\n")
        })
        .collect();
    fs::write(&path, text).map_err(|e| e.to_string())?;
    crate::record_transcript::ingest(w, &path)?;
    let payloads = payload_files(w)?;
    if payloads.len() < PAGES {
        return Err(format!("the run left {} payload files", payloads.len()));
    }
    w.section::<SecuritySteps>().payloads = payloads;

    Ok(())
}

/// The payload files the home holds.
fn payload_files(w: &mut World) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    crate::security_redaction::home_files(home(w)?.root(), &mut files)?;

    Ok(files
        .into_iter()
        .map(|(path, _)| path)
        .filter(|p| p.components().any(|c| c.as_os_str() == "payloads"))
        .collect())
}

#[then(
    regex = r#"^no byte sequence "([^"]+)" remains in any file under the ParleyInn home, free space inside those files included$"#
)]
fn marker_gone(w: &mut World, marker: String) -> Result<(), String> {
    match crate::security_redaction::found_in_home(w, &[marker.into_bytes()])? {
        Some(found) => Err(found),
        None => Ok(()),
    }
}

#[then(regex = r"^the run's payload files no longer exist$")]
fn payloads_gone(w: &mut World) -> Result<(), String> {
    let left: Vec<PathBuf> = w
        .section::<SecuritySteps>()
        .payloads
        .iter()
        .filter(|p| p.exists())
        .cloned()
        .collect();
    if left.is_empty() {
        return Ok(());
    }
    Err(format!("payload files remain: {left:?}"))
}

#[then(
    regex = r"^the documentation states that SSD erasure is not guaranteed without encryption at rest$"
)]
fn documented(_w: &mut World) -> Result<(), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../SECURITY.md");
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.contains("Without encryption at rest, physical erasure on SSDs is not guaranteed.") {
        return Ok(());
    }
    Err(format!("{} does not say it", path.display()))
}
