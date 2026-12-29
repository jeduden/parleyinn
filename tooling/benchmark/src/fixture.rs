//! What a benchmark's core runs over, made before each sample and
//! outside its time: for ingestion (NFR-04), a fresh home holding one
//! transcript under its transcript roots. `HOME` and `PARINN_HOME` both
//! point inside it, so a sample never reaches the machine's own home,
//! ParleyInn home or Claude Code configuration (ENG-14). For a planned
//! check's tool call (NFR-01, REC-27), a generated worktree whose clone
//! its samples share.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A recorded Claude Code 2.1.296 transcript whose lines all fit their
/// recorded shapes: the lines a synthetic transcript repeats.
const RECORDED: &str = include_str!(
    "../../../testdata/claude-code/2.1.296/transcripts/projects/-w-my-app/686aa14f-b535-45bc-9ed0-5400ea84bec7.jsonl"
);

/// The recall requests the search benchmark feeds the core: it
/// initializes, then asks `event_search` for a word nearly every line
/// holds, so the search ranks the newest 2,000 matches (NFR-03).
pub const SEARCH_REQUESTS: &str = concat!(
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    "\n",
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"event_search","arguments":{"query":"message","scope":"room","k":50}}}"#,
    "\n",
);

/// A transcript of `lines` lines: the recorded transcript's, repeated,
/// each copy's `uuid`s made its own, so no line repeats another's.
#[must_use]
pub fn transcript(lines: usize) -> String {
    let recorded: Vec<&str> = RECORDED.lines().collect();
    let mut out = String::new();
    for n in 0..lines {
        let copy = n / recorded.len().max(1);
        let line = recorded.get(n % recorded.len().max(1)).unwrap_or(&"");
        out.push_str(&line.replace("\"uuid\":\"", &format!("\"uuid\":\"c{copy}-")));
        out.push('\n');
    }

    out
}

/// The harness session the recorded transcript belongs to.
const RECORDED_SESSION: &str = "686aa14f-b535-45bc-9ed0-5400ea84bec7";

/// [`transcript`] of `lines` lines as run `run`'s own: its harness
/// session id and every `uuid` made the run's, so `n` of them are `n`
/// runs.
#[must_use]
pub fn run_transcript(lines: usize, run: usize) -> String {
    let session = format!("{run:08x}{}", &RECORDED_SESSION[8..]);
    transcript(lines)
        .replace(RECORDED_SESSION, &session)
        .replace("\"uuid\":\"c", &format!("\"uuid\":\"r{run}c"))
}

/// The default branch's list of checks in a generated clone: one check.
pub const PLANNED_LIST: &str = "fmt|cargo fmt\n";

/// Where a clone's list of checks is, as the repository names it.
pub const CHECKS: &str = ".parinn/checks";

/// The bytes of one generated line: `line `, 16 hexadecimal digits and
/// a newline.
const LINE: usize = 22;

/// The text of the generated file `n`, `size` bytes of lines no other
/// file repeats: what a person's worktree holds, as far as hashing it
/// goes. It reads no clock or randomness, so every run generates the
/// same worktree.
#[must_use]
pub fn generated(n: usize, size: usize) -> Vec<u8> {
    let mut state = (n as u64).wrapping_add(1);
    let mut out = Vec::with_capacity(size + LINE);
    while out.len() < size {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        out.extend(format!("line {state:016x}\n").as_bytes());
    }
    out.truncate(size);

    out
}

/// A generated worktree, removed when dropped: `files` tracked files of
/// `bytes` in all once committed, [`PLANNED_LIST`] at [`CHECKS`] among
/// them, the others a hundred to a directory.
#[derive(Debug)]
pub struct Worktree {
    root: PathBuf,
}

impl Worktree {
    /// Writes a fresh worktree of `files` files and `bytes` bytes under
    /// `base`.
    ///
    /// # Errors
    ///
    /// Fails when a file cannot be written, or `files` or `bytes` leave
    /// no room for the list of checks.
    pub fn generate(base: &Path, files: usize, bytes: u64) -> io::Result<Self> {
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let root = base.join(format!("parinn-benchmark-clone-{}-{n}", std::process::id()));
        let worktree = Self { root };
        let others = files.checked_sub(1);
        let rest = usize::try_from(bytes)
            .ok()
            .and_then(|b| b.checked_sub(PLANNED_LIST.len()));
        let (Some(others), Some(rest)) = (others, rest) else {
            return Err(io::Error::other("no room for the list of checks"));
        };
        let checks = worktree.root.join(CHECKS);
        fs::create_dir_all(checks.parent().unwrap_or(&worktree.root))?;
        fs::write(&checks, PLANNED_LIST)?;
        for i in 0..others {
            let size = rest / others + usize::from(i < rest % others);
            let dir = worktree.root.join(format!("d{:02}", i / 100));
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(format!("f{i:04}.txt")), generated(i, size))?;
        }

        Ok(worktree)
    }

    /// Its top level.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for Worktree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The command `parinn result-receipt plan`'s output `plan` gives its
/// first check, the list it planned from at `checks` named as the
/// repository does, [`CHECKS`]; none when it gives none.
#[must_use]
pub fn planned_command(plan: &str, checks: &str) -> Option<String> {
    let (_, rest) = plan.split_once(r#""command":""#)?;
    let mut command = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(command.replace(checks, CHECKS)),
            '\\' => command.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
                }
                other => other,
            }),
            c => command.push(c),
        }
    }
}

/// A fresh home for one sample, removed when dropped.
#[derive(Debug)]
pub struct Home {
    root: PathBuf,
}

/// Counts the homes this process made, so no two share a name.
static MADE: AtomicU64 = AtomicU64::new(0);

impl Home {
    /// A fresh home under `base`, readable only by its owner, holding
    /// `transcript` under its default transcript root.
    ///
    /// # Errors
    ///
    /// Fails when the home or the transcript cannot be written.
    pub fn with_transcript(base: &Path, transcript: &str) -> io::Result<Self> {
        Self::with_transcripts(base, &[("bench", transcript.to_owned())])
    }

    /// A fresh home as [`with_transcript`](Self::with_transcript) makes,
    /// holding each of `transcripts`, a name and its text, as
    /// `<name>.jsonl` under its default transcript root.
    ///
    /// # Errors
    ///
    /// Fails when the home or a transcript cannot be written.
    pub fn with_transcripts(base: &Path, transcripts: &[(&str, String)]) -> io::Result<Self> {
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let root = base.join(format!("parinn-benchmark-{}-{n}", std::process::id()));
        let projects = root.join(".claude").join("projects").join("-w-bench");
        fs::create_dir_all(&projects)?;
        let home = Self { root };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&home.root, fs::Permissions::from_mode(0o700))?;
        }
        for (name, text) in transcripts {
            fs::write(projects.join(format!("{name}.jsonl")), text)?;
        }

        Ok(home)
    }

    /// A fresh home holding `runs` transcripts of `lines` lines, each its
    /// own run's ([`run_transcript`]).
    ///
    /// # Errors
    ///
    /// As [`with_transcripts`](Self::with_transcripts).
    pub fn with_runs(base: &Path, runs: usize, lines: usize) -> io::Result<Self> {
        let transcripts: Vec<(String, String)> = (0..runs)
            .map(|r| (format!("run-{r}"), run_transcript(lines, r)))
            .collect();
        let named: Vec<(&str, String)> = transcripts
            .iter()
            .map(|(n, t)| (n.as_str(), t.clone()))
            .collect();
        Self::with_transcripts(base, &named)
    }

    /// The hook input of `hook` in Claude Code 2.1.296's recorded shape,
    /// naming this home's transcript.
    #[must_use]
    pub fn hook_input(&self, hook: &str) -> String {
        let transcript = self.root.join(".claude/projects/-w-bench/bench.jsonl");
        let own = match hook {
            "SessionStart" => r#","source":"startup""#,
            "UserPromptSubmit" => {
                r#","prompt_id":"b4d185a7-444a-48c7-b7b3-4f5da463e538","permission_mode":"default","prompt":"Reply with just the word A1.""#
            }
            _ => "",
        };

        format!(
            r#"{{"session_id":"bench","transcript_path":{},"cwd":"/w/bench","hook_event_name":{}{own}}}"#,
            json_string(&transcript.to_string_lossy()),
            json_string(hook),
        )
    }

    /// The `SessionStart` hook input naming this home's transcript, as
    /// [`hook_input`](Self::hook_input) gives it, with `cwd` the run's
    /// worktree.
    #[must_use]
    pub fn session_start_in(&self, cwd: &Path) -> String {
        self.hook_input("SessionStart").replace(
            r#""cwd":"/w/bench""#,
            &format!(r#""cwd":{}"#, json_string(&cwd.to_string_lossy())),
        )
    }

    /// The hook input of `hook`, `PreToolUse` or `PostToolUse`, on a
    /// `Bash` call of `command` in this home's harness session, in
    /// Claude Code 2.1.296's recorded shape.
    #[must_use]
    pub fn tool_call_input(&self, hook: &str, command: &str) -> String {
        let after = if hook == "PostToolUse" {
            r#","tool_response":{"stdout":"","stderr":"","interrupted":false,"isImage":false,"noOutputExpected":false},"duration_ms":28"#
        } else {
            ""
        };

        format!(
            r#"{{"session_id":"bench","transcript_path":"/elsewhere/forged.jsonl","cwd":"/elsewhere","prompt_id":"42e901b2-9dbf-4f74-aa71-f03b443f2fee","permission_mode":"default","effort":{{"level":"medium"}},"hook_event_name":{},"tool_name":"Bash","tool_input":{{"command":{},"description":"Run a check"}},"tool_use_id":"toolu_1"{after}}}"#,
            json_string(hook),
            json_string(command),
        )
    }

    /// Writes `text` to the file `name` in this home; its path.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    pub fn write(&self, name: &str, text: &str) -> io::Result<PathBuf> {
        let path = self.root.join(name);
        fs::write(&path, text)?;
        Ok(path)
    }

    /// A harness process's stand-in in this home: a link named `claude`
    /// to the system's shell, so a hook handler and an MCP server it
    /// starts find it as their harness session's (REC-13) and the
    /// server takes the handler's session binding. A Unix shell's path.
    ///
    /// # Errors
    ///
    /// Fails when the link cannot be made.
    #[cfg(unix)]
    pub fn harness(&self) -> io::Result<PathBuf> {
        let path = self.root.join("claude");
        std::os::unix::fs::symlink("/bin/sh", &path)?;
        Ok(path)
    }

    /// Copies `from`'s ParleyInn home into this home, which has none
    /// yet, each directory and file with its mode.
    ///
    /// # Errors
    ///
    /// Fails when `from` has none, this home has one already, or a file
    /// cannot be copied.
    pub fn copy_parinn_home(&self, from: &Self) -> io::Result<()> {
        copy_directory(&from.root.join(".parinn"), &self.root.join(".parinn"))
    }

    /// Whether this home's audit log holds an entry counting `counter`.
    ///
    /// # Errors
    ///
    /// Fails when the audit directory exists and cannot be read.
    pub fn counted(&self, counter: &str) -> io::Result<bool> {
        let Ok(listing) = fs::read_dir(self.root.join(".parinn").join("audit")) else {
            return Ok(false);
        };
        let wanted = format!("\"{counter}\"");
        for file in listing {
            if fs::read_to_string(file?.path()).is_ok_and(|text| text.contains(&wanted)) {
                return Ok(true);
            }
        }

        Ok(false)
    }

    /// The variables the core starts with: `HOME` and `PARINN_HOME`, both
    /// inside this home.
    #[must_use]
    pub fn env(&self) -> [(&'static str, PathBuf); 2] {
        [
            ("HOME", self.root.clone()),
            ("PARINN_HOME", self.root.join(".parinn")),
        ]
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Copies the directory `from` and all it holds to `to`, a new
/// directory, modes kept. A directory takes its mode once it is filled,
/// so one its owner may not write to is copied too.
fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
    let listing = fs::read_dir(from)?;
    fs::create_dir(to)?;
    for entry in listing {
        let entry = entry?;
        let (source, copy) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_directory(&source, &copy)?;
        } else {
            fs::copy(&source, &copy)?;
        }
    }

    fs::set_permissions(to, fs::metadata(from)?.permissions())
}

/// `text` as a JSON string.
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');

    out
}

#[cfg(test)]
mod tests;
