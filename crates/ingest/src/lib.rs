//! `parinn ingest` (REC-01 to REC-04, REC-07, REC-08, REC-22): reads a
//! transcript source into the record, incrementally and idempotently.
//!
//! - Each transcript is split by run (REC-02): each line belongs to the
//!   run of the harness's agent id, a line carrying none to the run of
//!   the transcript's first entry. Each run is an ingested run with its
//!   own ingest seat in the personal room, certified by the node's
//!   device key, so its events derive origin `ingested` and stay
//!   untrusted (REC-22). A later ingest of the same transcript source
//!   appends to the same writer.
//! - Each transcript source keeps an ingest position (REC-03), which
//!   moves in the transaction that appends the lines it covers; a
//!   source that shrank, or whose consumed prefix changed, starts a new
//!   transcript generation (REC-07), every earlier event kept.
//! - A line a harness fork repeats is recorded once (REC-04, [`repeat`]).
//! - The transcript parser classes each line from its structure
//!   (PRV-08): a `transcript_line` of one provenance class, or an
//!   `unparsed_line` of provenance `unparsed` (REC-05); a line that
//!   drifts from its recorded shape is kept whole as `harness_text`
//!   (REC-26). A typed line is `user` only once a hook observation read
//!   its harness session's process ancestry, not nested (PRV-15). A
//!   bookkeeping line ([`Bookkeeping`]) is recorded as any other line
//!   of its class, `harness_meta` or `harness_text`, is: its redacted
//!   text kept whole, and untrusted (PRV-02).
//! - The hook observations the hook handlers held for the transcript's
//!   harness session ([`observed`]) reach the record with it, as
//!   structural events of the device seat, each prompt line's prompt
//!   match among them ([`prompt`], REC-19, PRV-08).
//!
//! The transcript is read before anything is recorded, so a transcript
//! that cannot be read records nothing; every line is redacted (SEC-08)
//! before it is written. The harness account identifiers are learnt
//! from the whole transcript first, so a line before the one that names
//! them is redacted too.
//!
//! A source is never held whole: each pass reads it in windows of whole
//! lines ([`read::WINDOW_BYTES`]) and records a window before it reads
//! the next, and what a later pass reads must be what the first read. A
//! line longer than a window is never held whole (SEC-05): each pass
//! reads it a chunk at a time, its structure from its skeleton, its text
//! redacted a chunk at a time and appended from a spool.

pub mod completion;
pub mod event_marks;
mod held;
pub mod landmark;
pub mod live;
mod long_text;
pub mod observed;
pub mod prompt;
pub mod read;
mod reading;
pub mod repeat;
mod report;
pub mod run;
pub mod run_end;
mod run_graph;
mod skeleton;
pub mod spans;
mod stable;
mod survey;

pub use report::{Ingested, RunReport, UnreadSource};

mod failure;

/// The harness's bookkeeping lines, as the transcript parser tells them
/// apart: what reads a run's tool calls from the record skips them.
pub use transcript::{BOOKKEEPING, Bookkeeping};

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use administration::AdminError;
use administration::home::Home;
use key::KeyError;
use key::random::Entropy;
use redaction::Redactor;
use serde_json::{Value, json};
use store::StoreError;

/// Why an ingest recorded nothing, or stopped part way.
#[derive(Debug)]
pub enum IngestError {
    /// The transcript cannot be read.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A directory under a transcript root cannot be listed.
    List {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The transcript is not UTF-8.
    NotUtf8(PathBuf),
    /// The transcript holds no line.
    Empty(PathBuf),
    /// The file a long line's redacted text waits in cannot be made,
    /// written or read.
    Spool(std::io::Error),
    /// The transcript changed while it was read: what a later pass read
    /// is not what the first did, so it is to be read again.
    Changed { path: PathBuf },
    /// The transcript disappeared while a live ingest read it.
    Gone {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A harness account identifier is too long to redact.
    Redaction(redaction::PatternError),
    /// The random source failed.
    Key(KeyError),
    /// The home or the node failed.
    Admin(AdminError),
    /// The store failed.
    Store(StoreError),
    /// What an ingest recorded could not be read back whole for its
    /// report, which may name fewer runs than it appended to.
    Unreported(Box<IngestError>),
    /// The ingest stopped once it had begun to record the `lines` lines
    /// it read: what `report` counts stays, and the ingest position
    /// stands after it. The caller audits that report as any other, and
    /// audits and counts each failure on its own, by its
    /// [`cause`](Self::cause) (I6).
    /// `other_failures` is what failed beside `source` as the report was
    /// made, such as reading back the runs it appended to. No line is
    /// recorded without what follows from it, a prompt match included.
    Partial {
        report: Box<Ingested>,
        lines: usize,
        source: Box<IngestError>,
        other_failures: Vec<IngestError>,
    },
    /// A live ingest left the rewritten transcript source shown as
    /// `name` waiting for `parinn ingest`: a purge erased a line of it
    /// that kept no `uuid`, which a new transcript generation cannot
    /// refuse (REC-07).
    Waits { name: String },
    /// The caller's deadline passed, or it was told to stop, before all of
    /// what was asked for was read (ENG-03). What the store took by then
    /// stays, and the next call goes on from there.
    DeadlinePassed,
}

impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(f, "read the transcript {}: {source}", path.display())
            }
            Self::List { path, source } => {
                write!(f, "list the transcripts in {}: {source}", path.display())
            }
            Self::NotUtf8(path) => write!(f, "the transcript {} is not UTF-8", path.display()),
            Self::Empty(path) => write!(f, "the transcript {} holds no line", path.display()),
            Self::Spool(e) => write!(f, "spool a long transcript line: {e}"),
            Self::Changed { path } => write!(
                f,
                "the transcript {} changed while it was read",
                path.display()
            ),
            Self::Gone { path, source } => write!(
                f,
                "the transcript {} disappeared while it was read: {source}",
                path.display()
            ),
            Self::Redaction(e) => write!(f, "redact the transcript: {e}"),
            Self::Key(e) => write!(f, "{e}"),
            Self::Admin(e) => write!(f, "{e}"),
            Self::Store(e) => write!(f, "{e}"),
            Self::Unreported(e) => write!(f, "read back the runs recorded: {e}"),
            Self::Partial {
                report,
                lines,
                source,
                other_failures,
            } => {
                let other_failures: String = other_failures
                    .iter()
                    .map(|why| format!("; also failed: {why}"))
                    .collect();
                write!(
                    f,
                    "writer {} recorded {} of {lines} lines before the ingest stopped: {source}{other_failures}",
                    report.writer, report.events
                )
            }
            Self::Waits { name } => write!(
                f,
                "the rewritten transcript {name} waits for `parinn ingest`: a purged line of it keeps no `uuid`"
            ),
            Self::DeadlinePassed => f.write_str("the deadline passed before all of it was read"),
        }
    }
}

impl std::error::Error for IngestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. }
            | Self::List { source, .. }
            | Self::Gone { source, .. }
            | Self::Spool(source) => Some(source),
            Self::Redaction(e) => Some(e),
            Self::Key(e) => Some(e),
            Self::Admin(e) => Some(e),
            Self::Store(e) => Some(e),
            Self::Partial { source, .. } | Self::Unreported(source) => Some(&**source),
            Self::NotUtf8(_)
            | Self::Empty(_)
            | Self::Changed { .. }
            | Self::Waits { .. }
            | Self::DeadlinePassed => None,
        }
    }
}

impl From<StoreError> for IngestError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

/// The payload settings an ingest writes under (REC-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayloadSettings {
    /// Content whose canonical encoding is longer goes to the payload
    /// store (`payload.threshold_bytes`, REC-09).
    pub payload_threshold: usize,
}

impl Default for PayloadSettings {
    fn default() -> Self {
        Self {
            payload_threshold: store::DEFAULT_PAYLOAD_THRESHOLD,
        }
    }
}

/// What an ingest reads beside the transcript: its payload settings,
/// the harness sessions fork observations name beside those the store
/// holds (REC-04), the time on its clock, which only holds use, and the
/// deployment mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inputs {
    pub payload: PayloadSettings,
    /// The harness session ids a `SessionStart` hook observation with
    /// `source` = `fork` names.
    pub forks: BTreeSet<String>,
    /// Now, in milliseconds since the Unix epoch.
    pub now_ms: u64,
    /// Whether the deployment mode is `interactive` (PRV-04).
    pub interactive: bool,
    /// The most bytes of a source held at a time;
    /// [`read::WINDOW_BYTES`] when none.
    pub window_bytes: Option<usize>,
    /// The transcripts another running MCP server of this node holds a
    /// session binding for: a witnessed fork's line is held for one of
    /// them, never for another (REC-04).
    pub served: BTreeSet<PathBuf>,
}

/// Ingests the transcript at `path` as [`ingest_with`] does, with the
/// default [`Inputs`].
///
/// # Errors
///
/// As [`ingest_with`].
pub fn ingest_path(
    home: &Home,
    path: &Path,
    redactor: &Redactor,
    entropy: &mut dyn Entropy,
) -> Result<Ingested, IngestError> {
    ingest_with(home, path, redactor, &Inputs::default(), entropy)
}

/// Ingests the transcript source at `path`, a path resolved within the
/// allowed roots, into the node in `home`, starting the node first when
/// it has never started: the lines past its ingest position, each
/// redacted by `redactor` and the harness account identifiers the
/// transcript names, each appended to its run's writer. A writer closes
/// a segment at each turn end and subagent end the transcript records,
/// and at the end of what this ingest appends to it (REC-19). When the
/// MCP server ingesting the same source live got ahead of an append, or
/// a purge did, the source is read again from where it left off, up to
/// [`ATTEMPTS`] times; the report counts what each read recorded, and how
/// often it was read again (SEC-31, I6).
///
/// # Errors
///
/// Fails when the transcript cannot be read, is not UTF-8 or holds no
/// line, or when an identifier cannot be redacted, or the random
/// source, the home, the node or the store fails: with
/// [`IngestError::Partial`] once a read had begun to record.
pub fn ingest_with(
    home: &Home,
    path: &Path,
    redactor: &Redactor,
    inputs: &Inputs,
    entropy: &mut dyn Entropy,
) -> Result<Ingested, IngestError> {
    let mut read_again = 0;
    let mut cut = None;
    loop {
        let read = ingest_once(home, path, redactor, inputs, entropy);
        match report::joined(cut.take(), read) {
            Err(e) if e.position_moved() && read_again + 1 < ATTEMPTS => {
                read_again += 1;
                cut = report::Cut::of(e);
            }
            done => return report::read_again(done, read_again),
        }
    }
}

/// How many times [`ingest_with`] reads a source another ingest keeps
/// getting ahead of.
pub const ATTEMPTS: usize = 8;

impl Inputs {
    /// The most bytes of a source held at a time.
    fn window(&self) -> usize {
        self.window_bytes.unwrap_or(read::WINDOW_BYTES)
    }

    /// The longest line held whole.
    fn longest(&self) -> usize {
        match self.window() {
            0 => read::WINDOW_BYTES,
            window => window,
        }
    }
}

impl IngestError {
    /// Whether the source is to be read again, and nothing else failed:
    /// another ingest moved the ingest position first, a purge erased
    /// events this one planned its lines from, or the source changed
    /// while it was read. The next read goes on from there.
    #[must_use]
    pub fn position_moved(&self) -> bool {
        match self {
            Self::Changed { .. } => true,
            Self::Store(source) => source.moved(),
            Self::Partial {
                source,
                other_failures,
                ..
            } => other_failures.is_empty() && source.position_moved(),
            _ => false,
        }
    }

    /// This failure of a transcript that was there when the ingest
    /// began: one no longer found is [`Self::Gone`], so that it is not
    /// taken for one not written yet, also where it stopped the ingest
    /// part way (REC-08, I6).
    fn once_found(self) -> Self {
        match self {
            Self::Partial {
                report,
                lines,
                source,
                other_failures,
            } => Self::Partial {
                report,
                lines,
                source: Box::new(source.once_found()),
                other_failures,
            },
            Self::Read { path, source } if source.kind() == std::io::ErrorKind::NotFound => {
                Self::Gone { path, source }
            }
            other => other,
        }
    }
}

/// One read of the source [`ingest_with`] ingests.
fn ingest_once(
    home: &Home,
    path: &Path,
    redactor: &Redactor,
    inputs: &Inputs,
    entropy: &mut dyn Entropy,
) -> Result<Ingested, IngestError> {
    let survey = survey::Survey::of(path, inputs.window(), u64::MAX, &|| false)?;
    if survey.len == 0 {
        return Err(IngestError::Empty(path.to_path_buf()));
    }

    reading::ingest(
        home,
        &survey,
        redactor,
        inputs,
        &mut reading::Recorder::Cli,
        entropy,
        &|| false,
    )
}

/// The transcripts under `root`: every `.jsonl` file in it or a
/// directory below it, in path order, a subagent's among them. A
/// symbolic link to a transcript is listed as the link, for the caller
/// to resolve within the allowed roots (SEC-18); a linked directory,
/// which could loop, is not descended. A root that does not exist holds
/// none.
///
/// # Errors
///
/// Fails when `root` or a directory below it cannot be listed.
pub fn transcripts(root: &Path) -> Result<Vec<PathBuf>, IngestError> {
    let mut found = Vec::new();
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => walk(root, &mut found)?,
    }
    found.sort();

    Ok(found)
}

/// Adds each transcript in `dir` and the directories below it to
/// `found`.
fn walk(dir: &Path, found: &mut Vec<PathBuf>) -> Result<(), IngestError> {
    let failed = |source| IngestError::List {
        path: dir.to_path_buf(),
        source,
    };
    for entry in fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        if entry.file_type().map_err(failed)?.is_dir() {
            walk(&path, found)?;
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            found.push(path);
        }
    }

    Ok(())
}

/// Fails once the caller's deadline has `passed` (ENG-03).
fn in_time(passed: &dyn Fn() -> bool) -> Result<(), IngestError> {
    if passed() {
        return Err(IngestError::DeadlinePassed);
    }

    Ok(())
}

/// Whether the parsed transcript line `line` is the model reply that
/// ends a turn: an `assistant` line that stopped for any reason but a
/// tool call or a pause.
fn turn_end(line: &Value) -> bool {
    line["type"] == "assistant"
        && line["message"]["stop_reason"]
            .as_str()
            .is_some_and(|r| !matches!(r, "tool_use" | "pause_turn"))
}

/// Whether `text` is an RFC 3339 date and time, as a transcript
/// timestamp is: `YYYY-MM-DDTHH:MM:SS`, at most nine fraction digits,
/// then `Z` or an offset `+HH:MM`.
fn well_formed(text: &str) -> bool {
    let b = text.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    let date_time = digits(0..4)
        && at(4, b'-')
        && digits(5..7)
        && at(7, b'-')
        && digits(8..10)
        && at(10, b'T')
        && digits(11..13)
        && at(13, b':')
        && digits(14..16)
        && at(16, b':')
        && digits(17..19);
    let mut rest = b.get(19..).unwrap_or_default();
    if let Some(fraction) = rest.strip_prefix(b".") {
        let n = fraction.iter().take_while(|d| d.is_ascii_digit()).count();
        if n == 0 || n > 9 {
            return false;
        }
        rest = &fraction[n..];
    }
    let zone = rest == b"Z"
        || (rest.len() == 6
            && matches!(rest[0], b'+' | b'-')
            && rest[1..3].iter().all(u8::is_ascii_digit)
            && rest[3] == b':'
            && rest[4..6].iter().all(u8::is_ascii_digit));

    date_time && zone
}

/// What the content of a line's event says of its place: its number, and
/// its transcript generation past the first (REC-07).
fn place_of(generation: u64, line: u64) -> Value {
    let mut content = json!({"line": line});
    if generation > 1 {
        content["generation"] = json!(generation);
    }

    content
}

/// A line's content: its `place`, its redacted text, and how many
/// redactions the text holds when it holds any.
fn content(place: Value, text: &str, redactions: usize) -> Value {
    let mut content = place;
    content["text"] = json!(text);
    if redactions > 0 {
        content["redactions"] = json!(redactions);
    }

    content
}

#[cfg(test)]
mod tests;
