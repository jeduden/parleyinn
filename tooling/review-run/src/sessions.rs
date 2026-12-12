//! The harness sessions of a pull request's generalists, kept from one
//! review to the next so a generalist can go on where it stopped
//! (opt-in, `--sessions DIR`). A generalist's prefix and its earlier
//! reading are the dearest part of its run; resumed, they are read from
//! the prompt cache, which holds for an hour, and the generalist reads
//! only what the push changed. A generalist resumes only when its
//! session is whole, this round is an interdiff round, the session
//! ended at the head the previous review reviewed, and not more than
//! [`MAX_AGE_SECONDS`] ago, short of the cache's hour. Every other run
//! is a fresh one, and the run says why it did not resume. Reads no
//! clock itself: the time comes in as a closure.

use std::fs;
use std::path::{Path, PathBuf};

use review_eval::log::RunLog;
use serde::{Deserialize, Serialize};

/// The oldest a session may be, in seconds, and still be resumed: ten
/// minutes inside the prompt cache's hour.
pub const MAX_AGE_SECONDS: u64 = 3000;

/// What the directory keeps beside an agent's transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub session_id: String,
    pub head_sha: String,
    /// The work directory the session ran in: a transcript names the
    /// paths it read there, so it resumes in the same one alone.
    pub workdir: String,
    /// When the run ended, in Unix seconds.
    pub ended_at: u64,
}

/// Whether an agent's run resumed its session, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub resumed: bool,
    pub why: String,
}

/// What to do with one agent's run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The session to resume; none for a fresh one.
    pub resume: Option<String>,
    pub note: Note,
}

/// The kept sessions and what decides whether one resumes.
pub struct Sessions {
    /// The directory the transcripts and records are kept in.
    pub dir: PathBuf,
    /// The work directory the agents run in, as the harness names it.
    pub workdir: PathBuf,
    /// The configuration directory the agents write transcripts under.
    pub config: PathBuf,
    /// The head this review reviews, when known.
    pub head: Option<String>,
    /// The head the previous review reviewed, when its round is known.
    pub previous_head: Option<String>,
    /// Whether this round is an interdiff round.
    pub interdiff: bool,
    /// The time now, in Unix seconds.
    pub now: Box<dyn Fn() -> u64 + Send + Sync>,
}

/// Why a run is fresh: the first reason that holds.
const FULL: &str = "this round is a full round";
const NONE: &str = "no previous session of this agent";
const UNREADABLE: &str = "its previous session's record does not read";
const MISMATCH: &str = "its previous session did not end at the previous review's head";
const ELSEWHERE: &str = "its previous session ran in another work directory";
const OLD: &str = "its previous session ended more than 50 minutes ago";

impl Sessions {
    fn transcript(&self, agent: &str) -> PathBuf {
        self.dir.join(format!("{agent}.jsonl"))
    }

    fn record_file(&self, agent: &str) -> PathBuf {
        self.dir.join(format!("{agent}.json"))
    }

    /// Whether `agent` resumes its session, and why.
    #[must_use]
    pub fn choose(&self, agent: &str) -> Choice {
        match self.reason(agent) {
            Ok(id) => Choice {
                resume: Some(id),
                note: Note {
                    resumed: true,
                    why: "its previous session is whole, current and at the previous head"
                        .to_owned(),
                },
            },
            Err(why) => Choice {
                resume: None,
                note: Note {
                    resumed: false,
                    why,
                },
            },
        }
    }

    fn reason(&self, agent: &str) -> Result<String, String> {
        if !self.interdiff {
            return Err(FULL.to_owned());
        }
        if !safe(agent) {
            return Err(NONE.to_owned());
        }
        let (transcript, file) = (self.transcript(agent), self.record_file(agent));
        if !transcript.is_file() || !file.is_file() {
            return Err(NONE.to_owned());
        }
        let record: Record = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .ok_or_else(|| UNREADABLE.to_owned())?;
        if !safe(&record.session_id) {
            return Err(UNREADABLE.to_owned());
        }
        if self.previous_head.as_deref() != Some(record.head_sha.as_str()) {
            return Err(MISMATCH.to_owned());
        }
        if record.workdir != self.workdir.to_string_lossy() {
            return Err(ELSEWHERE.to_owned());
        }
        if (self.now)().saturating_sub(record.ended_at) > MAX_AGE_SECONDS {
            return Err(OLD.to_owned());
        }

        Ok(record.session_id)
    }

    /// Puts `agent`'s kept transcript where the harness reads session
    /// `id` of a run in the work directory.
    ///
    /// # Errors
    ///
    /// Fails when the transcript cannot be copied.
    pub fn restore(&self, agent: &str, id: &str) -> Result<(), String> {
        let to = self.place(&self.workdir).join(format!("{id}.jsonl"));
        let from = self.transcript(agent);
        to.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::copy(&from, &to).map(drop))
            .map_err(|e| format!("restore {} to {}: {e}", from.display(), to.display()))
    }

    /// Keeps the session `log` shows `agent` ran as: its transcript and
    /// a record of its head and end.
    ///
    /// # Errors
    ///
    /// Fails when the log names no session, the head is unknown, the
    /// transcript is not found or a file cannot be written.
    pub fn keep(&self, agent: &str, log: &RunLog) -> Result<(), String> {
        let id = &log.session_id;
        if !safe(id) {
            return Err("its log names no session".to_owned());
        }
        if !safe(agent) {
            return Err(format!("{agent:?} is no name to keep a session under"));
        }
        let head = self.head.clone().ok_or("the head is unknown")?;
        let from = self.find(id, &log.cwd).ok_or_else(|| {
            format!(
                "no transcript of session {id} under {}",
                self.config.display()
            )
        })?;
        let record = Record {
            session_id: id.clone(),
            head_sha: head,
            workdir: self.workdir.to_string_lossy().into_owned(),
            ended_at: (self.now)(),
        };
        let text = serde_json::to_string(&record).map_err(|e| e.to_string())?;
        fs::create_dir_all(&self.dir)
            .and_then(|()| fs::copy(&from, self.transcript(agent)))
            .and_then(|_| fs::write(self.record_file(agent), text))
            .map_err(|e| format!("keep session in {}: {e}", self.dir.display()))
    }

    /// The directory the harness keeps a run in `cwd`'s transcripts in.
    fn place(&self, cwd: &Path) -> PathBuf {
        self.config.join("projects").join(munged(cwd))
    }

    /// The transcript of session `id`: under its work directory's place,
    /// else under any place, which needs no rule for the name.
    fn find(&self, id: &str, cwd: &str) -> Option<PathBuf> {
        let name = format!("{id}.jsonl");
        let own = self.place(Path::new(cwd)).join(&name);
        if !cwd.is_empty() && own.is_file() {
            return Some(own);
        }
        fs::read_dir(self.config.join("projects"))
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path().join(&name))
            .find(|p| p.is_file())
    }
}

/// The configuration directory the agents write transcripts under: the
/// staged credential's, else the one `var` (`CLAUDE_CONFIG_DIR`) names,
/// else `.claude` under `home`.
#[must_use]
pub fn config_of(credential: Option<&Path>, var: Option<&str>, home: Option<&str>) -> PathBuf {
    credential
        .map(Path::to_path_buf)
        .or_else(|| var.filter(|v| !v.is_empty()).map(PathBuf::from))
        .unwrap_or_else(|| Path::new(home.unwrap_or_default()).join(".claude"))
}

/// The machine's time in Unix seconds.
#[must_use]
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The name the harness gives a work directory under `projects/`: every
/// character that is no ASCII letter or digit becomes a hyphen.
#[must_use]
pub fn munged(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Whether `name` is safe as a file name: letters, digits, hyphens and
/// underscores.
#[must_use]
pub fn safe(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The prompt a resumed generalist gets in place of its first one.
#[must_use]
pub fn resumed_prompt(pack: &str) -> String {
    format!(
        "A new push follows your last report. Your weighing pack, `{pack}`, is at its usual \
         path and now holds only what changed since then: read it whole. Give your full \
         report again, in the same format: keep each earlier finding that still holds on \
         the new head, drop each the push fixed, and add the new ones."
    )
}

#[cfg(test)]
mod tests;
