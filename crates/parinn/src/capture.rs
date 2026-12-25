//! The MCP server's live ingest (REC-13), on a thread of its own beside
//! the requests it serves.
//!
//! - It takes the session bindings the `SessionStart` hook handlers of
//!   its own harness process recorded, and ingests nothing as witnessed
//!   before. Each transcript path resolves within the transcript roots
//!   (SEC-18); a subagent's transcript under the main one's
//!   `subagents` directory resolves the same way as it appears.
//! - Every [`POLL`] it ingests what each transcript gained into its
//!   runs' run seats, whose keys it holds in memory alone (SEC-10), and
//!   reads the tool-use ids of the lines ingest read, by run, for the
//!   server to find each tool call's run by (PRV-14).
//! - While capture is off it does neither, and the server serves no run
//!   (ADM-02).
//! - When it stops, it audits each transcript it left short of its end
//!   under `ingest_remainder_left`, closes its run seats' open segments
//!   (REC-19) and clears its start marker. A server killed first leaves
//!   the marker, which the next MCP server or `parinn ingest` finds, and
//!   audits the remainder for it ([`count_stopped`]).
//!
//! The MCP server's start marker is a file in the home's `mcp`
//! directory naming the transcripts its server ingests, which the server
//! holds a file lock on while it runs: one whose lock a reader can take
//! was left by a server that stopped without clearing it (NFR-02's start
//! marker, of the MCP server).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::settings::capture_unread;
use crate::{index_gaps, merge};
use administration::AdminError;
use administration::home::Home;
use allowed_root::{Access, AllowedRoots};
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use ingest::live::{RunSeats, ingest_live};
use ingest::run::{Defaults, RunKey};
use ingest::{IngestError, Ingested};
use key::random::{OsEntropy, draw};
use redaction::Redactor;
use serde_json::Value;
use store::{Store, StoreError};

mod state;
use state::{CaptureState, LastRead};

/// How often live ingest reads its transcripts again.
pub(crate) const POLL: Duration = Duration::from_millis(100);

/// How often a run seat's writer closes its open segment while live
/// ingest appends to it (REC-19).
pub(crate) const SEGMENT_EVERY: Duration = Duration::from_secs(30);

/// How often a call waiting for its tool-use id looks again.
const LOOK: Duration = Duration::from_millis(10);

/// The directory of the MCP servers' start markers, in the home.
const MARKERS: &str = "mcp";

/// The file in the home whose seconds a development build's live ingest
/// reads as the time, when a test leaves one: its way to move the clock
/// past REC-04's 30 s without waiting. A release build never reads it.
pub(crate) const TEST_CLOCK: &str = "test-clock";

/// The seconds the file `path` holds, if it holds them.
fn left_by_test(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// What live ingest shares with the server: the runs of each tool-use
/// id its ingest read, whether it holds a session binding, whether
/// capture is off, and whether it should stop.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    tool_uses: Mutex<BTreeMap<String, BTreeSet<String>>>,
    serving: AtomicBool,
    off: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    /// Tells live ingest to stop.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn runs_of(&self, tool_use_id: &str) -> Vec<String> {
        self.tool_uses
            .lock()
            .map(|t| t.get(tool_use_id).into_iter().flatten().cloned().collect())
            .unwrap_or_default()
    }

    fn read(&self, tool_use_id: String, run: String) {
        if let Ok(mut t) = self.tool_uses.lock() {
            t.entry(tool_use_id).or_default().insert(run);
        }
    }
}

/// Finds each tool call's run through what live ingest read (PRV-14).
#[derive(Debug, Clone)]
pub(crate) struct Finder(pub(crate) Arc<Shared>);

impl mcp::tool_call::Runs for Finder {
    /// Whether ingest reads the lines that name each call's run: not
    /// before it holds a session binding, nor while capture is off, when no
    /// call could find its run (ADM-02).
    fn serving(&self) -> bool {
        self.holds_session_binding() && !self.0.off.load(Ordering::SeqCst)
    }

    fn holds_session_binding(&self) -> bool {
        self.0.serving.load(Ordering::SeqCst)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "a call waits for ingest at most its bound in wall-clock time (PRV-14); \
                  no derived artifact reads it (I10)"
    )]
    fn find(&self, tool_use_id: &str, wait: Duration) -> (Vec<String>, Duration) {
        let started = Instant::now();
        loop {
            let runs = self.0.runs_of(tool_use_id);
            let waited = started.elapsed();
            if !runs.is_empty() || waited >= wait {
                return (runs, waited);
            }
            std::thread::sleep(LOOK);
        }
    }
}

/// The name of the run `key` names, as the log and a tool call's
/// finding give it: its harness session, and the harness's agent id for
/// a subagent's run.
pub(crate) fn run_name(key: &RunKey) -> String {
    match &key.agent_id {
        Some(agent) => format!("{}/{agent}", key.harness_session),
        None => key.harness_session.clone(),
    }
}

/// One bound harness session: its main run's transcript, resolved.
#[derive(Debug, Clone)]
struct Bound {
    main: PathBuf,
}

impl Bound {
    /// The directory a subagent's transcript of the session lies in.
    fn subagents(&self) -> PathBuf {
        let stem = self.main.file_stem().unwrap_or_default();
        self.main.with_file_name(stem).join("subagents")
    }
}

/// What live ingest needs, owned, so it runs on a thread of its own.
pub(crate) struct Capture {
    pub(crate) home: Home,
    pub(crate) roots: AllowedRoots,
    pub(crate) redactor: Redactor,
    pub(crate) inputs: ingest::Inputs,
    /// The server's own harness process, whose session bindings it takes.
    pub(crate) harness: Option<u32>,
    /// The OS user's home directory, above which no repository is looked
    /// for (LANE-02).
    pub(crate) ceiling: Option<PathBuf>,
    /// A development build's seam: ingest no further than this many
    /// lines of a transcript.
    pub(crate) limit: Option<usize>,
    /// The wall clock, in seconds since the Unix epoch, for audit
    /// entries.
    pub(crate) clock: Box<dyn Fn() -> u64 + Send>,
    pub(crate) shared: Arc<Shared>,
}

/// Live ingest as it runs.
pub(crate) struct Running {
    capture: Capture,
    seats: RunSeats,
    sessions: Vec<Bound>,
    /// Each transcript read, by its resolved path, and how far its
    /// tool-use ids are read.
    transcripts: BTreeMap<PathBuf, u64>,
    /// The paths refused, each audited once.
    refused: BTreeSet<PathBuf>,
    /// The paths whose tool-use ids failed to scan, each audited once
    /// until a scan succeeds.
    unscanned: BTreeSet<PathBuf>,
    /// The rewritten transcripts left waiting for `parinn ingest`, each
    /// audited once until it is ingested again (REC-07).
    waiting: BTreeSet<PathBuf>,
    marker: Option<StartMarker>,
    /// Whether capture is on, as the last round read it.
    state: CaptureState,
    /// Whether the last round could not take the session bindings.
    untaken: bool,
    /// When its run seats' open segments last closed, and how often
    /// they close while it appends (REC-19).
    closed: Instant,
    close_every: Duration,
}

impl Capture {
    /// Starts live ingest: takes the session bindings already recorded
    /// and reads what their transcripts hold, before the server answers
    /// its first call.
    pub(crate) fn start(self) -> Running {
        let mut running = Running {
            capture: self,
            seats: RunSeats::default(),
            sessions: Vec::new(),
            transcripts: BTreeMap::new(),
            refused: BTreeSet::new(),
            unscanned: BTreeSet::new(),
            waiting: BTreeSet::new(),
            marker: None,
            state: CaptureState::default(),
            untaken: false,
            closed: now_instant(),
            close_every: SEGMENT_EVERY,
        };
        running.look();

        running
    }
}

impl Running {
    /// Runs live ingest until told to stop, then audits what it left,
    /// closes its run seats' segments and clears its start marker.
    pub(crate) fn run(mut self) {
        while !self.capture.shared.stopping() {
            std::thread::sleep(POLL);
            self.look();
        }
        self.stop();
    }

    /// One round of live ingest: takes the session bindings held since
    /// the last and reads what each transcript gained; nothing while
    /// capture is off (ADM-02). A server below no harness process takes no
    /// session binding, so it has no run whose capture could be off.
    fn look(&mut self) {
        if let Some(harness) = self.capture.harness {
            let (store, read) = self.read_state();
            if self.stands_down(read) {
                return;
            }
            if let Some(mut store) = store {
                self.take_bindings(&mut store, harness);
            }
        }
        self.poll();
    }

    /// Whether capture is on as the store now says, and that store: a round
    /// opens it once, for this and for the session bindings it takes, whose
    /// repository bind keeps to the payload threshold (REC-09).
    fn read_state(&self) -> (Option<Store>, Result<LastRead, AdminError>) {
        let threshold = self.capture.inputs.payload.payload_threshold;
        match Store::open(&self.capture.home.store()) {
            Ok(store) => {
                let read = self.state.read(&self.capture.home, &store);
                (Some(store.with_payload_threshold(threshold)), read)
            }
            Err(e) => (None, Err(e.into())),
        }
    }

    /// Whether capture is off, by what the round `read`. Where it could not
    /// read, that is audited, counted and logged (I6), and what was read
    /// last stands. As capture turns off the server closes its run seats'
    /// open segments, which it stops appending to (REC-19). It keeps its
    /// transcripts and its start marker, so it resumes at each ingest
    /// position once capture is on again, and one that stops before then
    /// audits what it left (REC-13).
    fn stands_down(&mut self, read: Result<LastRead, AdminError>) -> bool {
        if let Some(error) = self.state.keep(read) {
            self.audit(&capture_unread("mcp"));
            // After the audit entry, which must not wait on the log.
            tracing::warn!(%error, "read whether capture is on");
        }
        let off = self.state.is_off();
        let was_off = self.capture.shared.off.swap(off, Ordering::SeqCst);
        if off && !was_off && !self.seats.runs().is_empty() {
            self.close_segments();
        }

        off
    }
}

impl Running {
    fn audit(&self, occurrence: &Occurrence) {
        self.audited(occurrence);
    }

    /// Whether the audit log took `occurrence`.
    fn audited(&self, occurrence: &Occurrence) -> bool {
        Log::new(self.capture.home.audit())
            .append(occurrence, self.now())
            .is_ok()
    }

    /// Now, in seconds since the Unix epoch: the clock, or, in a
    /// development build, the seconds a test left in the home's
    /// [`TEST_CLOCK`] file.
    fn now(&self) -> u64 {
        let left = cfg!(debug_assertions)
            .then(|| left_by_test(&self.capture.home.root().join(TEST_CLOCK)))
            .flatten();
        left.unwrap_or_else(|| (self.capture.clock)())
    }

    /// Takes every session binding `store` holds of `harness`, its harness
    /// process, that no MCP server took, each transcript path resolved
    /// within the transcript roots or the run's worktree. Where the store
    /// gives none up, the next round tries again: that is audited, counted
    /// and logged once until a round takes them (I6), and one that stays
    /// untaken is counted too (REC-19).
    fn take_bindings(&mut self, store: &mut Store, harness: u32) {
        let taken = match store.take_bindings(harness) {
            Ok(taken) => taken,
            Err(error) => return self.bindings_not_taken(&error),
        };
        self.untaken = false;
        self.bind_repositories(store, &taken);
        for held in taken {
            self.capture.shared.serving.store(true, Ordering::SeqCst);
            // The run's worktree, from the cwd of the session binding it
            // holds, is an allowed root for reading (SEC-18).
            let cwd = Path::new(&held.observation.cwd);
            self.capture.roots = self.capture.roots.clone().with_worktree(cwd);
            let path = PathBuf::from(&held.observation.transcript_path);
            if let Some(main) = self.resolve(&path) {
                self.sessions.push(Bound { main });
            }
        }
    }

    /// Audits, once until a round takes them, that the session bindings
    /// could not be taken: a round comes every 100 ms.
    fn bindings_not_taken(&mut self, error: &StoreError) {
        if std::mem::replace(&mut self.untaken, true) {
            return;
        }
        self.audit(&Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::LiveIngestFailed,
            operation: "mcp",
            detail: "the session bindings could not be taken; the next round tries again",
        });
        // After the audit entry, which must not wait on the log.
        tracing::warn!(%error, "take the session bindings");
    }

    /// Binds the identity of the repositories the session bindings just
    /// taken showed, a hook event that fired after this server started
    /// included (LANE-02).
    fn bind_repositories(&self, store: &mut Store, taken: &[store::Held]) {
        let home = &self.capture.home;
        if let Ok(node) = administration::node::Node::find(home, store) {
            let say = |occurrence: &Occurrence| {
                self.audited(occurrence);
            };
            crate::repository_identity::bind_held(
                &say,
                self.capture.ceiling.as_deref(),
                store,
                &node,
                taken.to_vec(),
                &crate::repository_identity::start_deadline(),
            );
        }
    }

    /// `path` resolved within the allowed roots; none, audited once,
    /// when it lies outside them (SEC-18).
    fn resolve(&mut self, path: &Path) -> Option<PathBuf> {
        match self.capture.roots.resolve(path, Access::Read) {
            Ok(allowed) => Some(allowed.path().to_path_buf()),
            Err(_) => {
                self.refuse(path);
                None
            }
        }
    }

    /// Audits, once, a transcript path refused: outside the transcript
    /// roots, or a link swapped in after its check.
    fn refuse(&mut self, path: &Path) {
        if self.refused.insert(path.to_path_buf()) {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Rejected,
                counter: Counter::PathOutsideAllowedRoots,
                operation: "mcp",
                detail: "path outside allowed roots",
            });
        }
    }

    /// Whether `path`, resolved when it was bound, still resolves to
    /// itself within the allowed roots: a missing part of it made since
    /// as a link, out of the roots or not, is refused, audited once.
    fn still_resolves(&mut self, path: &Path) -> bool {
        let same = self
            .capture
            .roots
            .resolve(path, Access::Read)
            .is_ok_and(|allowed| allowed.path() == path);
        if !same {
            self.refuse(path);
        }
        same
    }

    /// The transcripts of the bound harness sessions: each main run's
    /// and each subagent's that has appeared, resolved again before each
    /// read (SEC-18).
    fn transcripts(&mut self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for bound in self.sessions.clone() {
            if !self.still_resolves(&bound.main) {
                continue;
            }
            found.push(bound.main.clone());
            let Ok(listing) = fs::read_dir(bound.subagents()) else {
                continue;
            };
            let mut subagents: Vec<PathBuf> = listing
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
                .filter(|p| !self.refused.contains(p))
                .collect();
            subagents.sort();
            for path in subagents {
                let read = if self.transcripts.contains_key(&path) {
                    self.still_resolves(&path).then_some(path)
                } else {
                    self.resolve(&path)
                };
                found.extend(read);
            }
        }

        found
    }

    /// Ingests what each transcript gained, and reads the tool-use ids
    /// of the lines it read.
    fn poll(&mut self) {
        let transcripts = self.transcripts();
        let new = transcripts
            .iter()
            .any(|t| !self.transcripts.contains_key(t));
        for path in &transcripts {
            self.transcripts.entry(path.clone()).or_insert(0);
        }
        if new {
            self.marker = StartMarker::leave(&self.capture.home, &transcripts, self.marker.take());
        }
        // Each read leaves its ingest marker at the time it reads (ADM-09),
        // and holds a fork's line only for a transcript another server
        // holds a session binding for (REC-04).
        let inputs = ingest::Inputs {
            now_ms: self.now().saturating_mul(1000),
            served: served_elsewhere(&self.capture.home, &transcripts),
            ..self.capture.inputs.clone()
        };
        for path in transcripts {
            let read = ingest_live(
                &self.capture.home,
                &path,
                &self.capture.redactor,
                &inputs,
                &mut self.seats,
                self.capture.limit,
                &mut OsEntropy,
            );
            if read.is_ok() {
                self.waiting.remove(&path);
            }
            match read {
                Ok(Some(ingested)) => self.audit_ingested(&ingested),
                Ok(None) => {}
                Err(e) => self.failed(&path, &e),
            }
            self.read_line_fields(&path);
        }
        if self.closed.elapsed() >= self.close_every {
            self.close_segments();
            self.closed = now_instant();
        }
    }

    /// Closes each run seat's open segment (REC-19), and merges what has
    /// closed (REC-25).
    fn close_segments(&self) {
        match Store::open(&self.capture.home.store()) {
            Ok(mut store) => {
                for (_, writer) in self.seats.runs() {
                    let _ = store.close_segment(writer);
                }
                merge::merge(&mut store, "mcp", &|o| self.audit(o));
            }
            Err(e) => merge::failed(&e, "mcp", &|o| self.audit(o)),
        }
    }

    /// Audits an ingest that failed: a link swapped in for a transcript
    /// is refused; one another ingest got ahead of, or not written yet,
    /// is read again next time, while one that disappeared as it was read
    /// is a failure (REC-08); a rewritten one that waits for `parinn
    /// ingest` is audited once until it is ingested again (REC-07).
    fn failed(&mut self, path: &Path, e: &IngestError) {
        match e {
            e if e.position_moved() => {}
            IngestError::Read { source, .. } if source.kind() == io::ErrorKind::NotFound => {}
            IngestError::Read { source, .. } if source.kind() == io::ErrorKind::InvalidInput => {
                self.transcripts.remove(path);
                self.sessions.retain(|b| b.main != path);
                self.refuse(path);
            }
            IngestError::Waits { name } => {
                if self.waiting.insert(path.to_path_buf()) {
                    self.audit(&keyed(
                        Kind::Rejected,
                        Counter::TranscriptGenerationWaits,
                        "a rewritten transcript with a purged line that kept no `uuid` waits for `parinn ingest`:",
                        name,
                    ));
                }
            }
            _ => self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::LiveIngestFailed,
                operation: "mcp",
                detail: "a transcript could not be ingested; the next read tries again",
            }),
        }
    }

    /// Audits what one live ingest found: each redaction, unparsed line,
    /// format drift, new generation, witnessed repeat, refused or unchecked
    /// repeat of a purged line, hold begun and line released (I6).
    fn audit_ingested(&self, ingested: &Ingested) {
        for rule in ingested.redactions.iter() {
            self.audit(&keyed(
                Kind::Redacted,
                Counter::Redacted,
                "redacted by rule",
                rule,
            ));
        }
        for _ in 0..ingested.scan_limited {
            self.audit(&crate::scan_limited_occurrence("mcp"));
        }
        for _ in 0..ingested.unparsed {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::EventsUnparsed,
                operation: "mcp",
                detail: "stored a transcript line it cannot parse as an unparsed event",
            });
        }
        for drift in &ingested.drifts {
            self.audit(&keyed(
                Kind::Rejected,
                Counter::FormatDrift,
                "format drift",
                drift,
            ));
        }
        if ingested.new_generation {
            self.audit(&keyed(
                Kind::Truncated,
                Counter::NewTranscriptGeneration,
                "new transcript generation of",
                &ingested.name,
            ));
        }
        for _ in 0..ingested.witnessed_repeats {
            self.audit(&keyed(
                Kind::Coalesced,
                Counter::WitnessedRepeatRecorded,
                "witnessed line repeating another transcript recorded as its own event in",
                &ingested.name,
            ));
        }
        self.audit_purged_repeats(ingested);
        if ingested.hold_started {
            self.audit(&keyed(
                Kind::Truncated,
                Counter::RepeatHeld,
                "repeated lines held at an ingest marker in",
                &ingested.name,
            ));
        }
        for _ in 0..ingested.released {
            self.audit(&keyed(
                Kind::TimedOut,
                Counter::RepeatReleased,
                "repeated line released into its own run in",
                &ingested.name,
            ));
        }
        for unread in &ingested.unread_sources {
            let why = unread.why.as_str();
            tracing::warn!(error = why, "read a sibling transcript");
            self.audit(&crate::sourcing::unread_occurrence("mcp", &unread.name));
        }
        self.audit_index_gaps(ingested);
    }

    /// Audits each line refused for its purged `uuid`, and each recorded
    /// unchecked against purged lines (REC-04, REC-07, I6).
    fn audit_purged_repeats(&self, ingested: &Ingested) {
        for _ in 0..ingested.refused {
            self.audit(&keyed(
                Kind::Rejected,
                Counter::RepeatOfPurgedRefused,
                "refused a repeated line whose `uuid` names a purged event, in",
                &ingested.name,
            ));
        }
        for _ in 0..ingested.unchecked {
            self.audit(&keyed(
                Kind::Failed,
                Counter::RepeatOfPurgedUnchecked,
                "recorded a line that keeps no `uuid`, unchecked against purged lines, in",
                &ingested.name,
            ));
        }
    }

    /// Audits, once each, the events the search index leaves out that no
    /// ingest reported yet, and logs what it could not (REC-11, I6).
    fn audit_index_gaps(&self, ingested: &Ingested) {
        if let Some(why) = &ingested.index_gaps_unread {
            self.audit(&index_gaps::lookup_failed("mcp"));
            tracing::warn!(error = why.as_str(), "look up the search index gaps");
        }
        let done = index_gaps::report(&self.capture.home, &ingested.index_gaps, "mcp", &mut |o| {
            self.audited(o)
        });
        if let Some(problem) = index_gaps::problem(&done) {
            tracing::warn!(error = problem.as_str(), "audit the search index gaps");
        }
    }

    /// Reads the tool-use ids and checks the path fields of the lines of
    /// the transcript at `path` that ingest read since the last time.
    /// A transcript line's `cwd` never becomes an allowed root; an
    /// outside one is rejected and audited (SEC-18).
    fn read_line_fields(&mut self, path: &Path) {
        let Some(from) = self.transcripts.get(path).copied() else {
            return;
        };
        let read = Store::open(&self.capture.home.store())
            .and_then(|s| s.source(&path.to_string_lossy()))
            .ok()
            .flatten()
            .map_or(0, |s| s.position.offset);
        if read <= from {
            return;
        }
        if let Err(e) = self.scan(path, from, read) {
            self.audit_unscanned(path, &e);
            return;
        }
        self.unscanned.remove(path);
        self.transcripts.insert(path.to_path_buf(), read);
    }

    /// Reads the lines of the transcript at `path` between the bytes
    /// `from` and `to`, a line at a time.
    fn scan(&mut self, path: &Path, from: u64, to: u64) -> io::Result<()> {
        let defaults = Defaults::of(path);
        let unread = ingest::read::each_line(path, from, to, &mut |line| {
            let parsed: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            if let Some(cwd) = parsed["cwd"].as_str() {
                self.resolve(Path::new(cwd));
            }
            let run = run_name(&defaults.key(&parsed));
            for id in tool_use_ids(&parsed) {
                self.capture.shared.read(id, run.clone());
            }
        })?;
        if unread > 0 {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::LiveIngestFailed,
                operation: "mcp",
                detail: "a long transcript line's structure could not be read, so it gave no tool-use ids",
            });
        }

        Ok(())
    }

    /// Audits, once until it reads again, a transcript whose tool-use ids
    /// could not be scanned; the next poll tries again. One gone gives
    /// none: its loss is counted where it is found (REC-08, I6).
    fn audit_unscanned(&mut self, path: &Path, e: &io::Error) {
        if e.kind() == io::ErrorKind::NotFound || !self.unscanned.insert(path.to_path_buf()) {
            return;
        }
        let why = e.to_string();
        tracing::warn!(error = why.as_str(), "scan a transcript's tool uses");
        self.audit(&Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::LiveIngestFailed,
            operation: "mcp",
            detail: "a transcript's tool-use ids could not be read; the next read tries again",
        });
    }

    /// Audits each transcript left short of its end, closes the run
    /// seats' open segments, and clears the start marker.
    fn stop(self) {
        let home = &self.capture.home;
        for name in remainders(home, self.transcripts.keys()) {
            self.audit(&remainder(&name, "mcp"));
        }
        self.close_segments();
        if let Some(marker) = self.marker {
            marker.clear();
        }
    }
}

/// An entry under `counter` naming `key`, of the MCP server.
fn keyed<'a>(kind: Kind, counter: Counter, detail: &'static str, key: &'a str) -> Occurrence<'a> {
    Occurrence::Keyed {
        kind,
        counter,
        operation: "mcp",
        detail,
        key,
    }
}

/// The entry auditing the remainder an MCP server left of the
/// transcript `name`, by the reader `operation` names.
fn remainder<'a>(name: &'a str, operation: &'static str) -> Occurrence<'a> {
    Occurrence::Keyed {
        kind: Kind::Truncated,
        counter: Counter::IngestRemainderLeft,
        operation,
        detail: "an MCP server stopped short of a transcript's end, at its ingest marker:",
        key: name,
    }
}

/// The name of each of `paths` whose ingest position stands short of
/// its complete lines: what an MCP server left of it.
fn remainders<'p>(home: &Home, paths: impl Iterator<Item = &'p PathBuf>) -> Vec<String> {
    let Ok(store) = Store::open(&home.store()) else {
        return Vec::new();
    };
    paths
        .filter(|path| {
            let read = store
                .source(&path.to_string_lossy())
                .ok()
                .flatten()
                .map_or(0, |s| s.position.offset);
            // One that cannot be read may hold more than was ingested.
            match ingest::read::complete_end(path, None) {
                Ok(complete) => read < complete,
                Err(e) => e.kind() != io::ErrorKind::NotFound,
            }
        })
        .map(|path| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect()
}

/// The tool-use ids a parsed transcript line carries: each `tool_use`
/// block of an `assistant` line's message.
fn tool_use_ids(line: &Value) -> Vec<String> {
    if line["type"] != "assistant" {
        return Vec::new();
    }
    line["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "tool_use")
        .filter_map(|block| block["id"].as_str().map(str::to_owned))
        .collect()
}

/// Now, for the segments' 30 s close.
#[expect(
    clippy::disallowed_methods,
    reason = "a segment closes every 30 s of wall-clock time while a run appends (REC-19); \
              no derived artifact reads it (I10)"
)]
fn now_instant() -> Instant {
    Instant::now()
}

/// The MCP server's start marker: a file naming the transcripts it
/// ingests, locked while the server runs.
#[derive(Debug)]
struct StartMarker {
    path: PathBuf,
    _file: fs::File,
}

impl StartMarker {
    /// A start marker in `home` naming `transcripts`, written anew in
    /// place of `old`; none, with `old` kept, when it cannot be.
    fn leave(home: &Home, transcripts: &[PathBuf], old: Option<Self>) -> Option<Self> {
        let path = match &old {
            Some(marker) => marker.path.clone(),
            None => new_marker_path(home).ok()?,
        };
        let staged = path.with_extension("staged");
        let written = write_owner_only(&staged, transcripts).and_then(|()| {
            let file = fs::OpenOptions::new().read(true).open(&staged)?;
            file.try_lock().map_err(io::Error::other)?;
            fs::rename(&staged, &path)?;
            Ok(file)
        });
        match written {
            Ok(file) => Some(Self { path, _file: file }),
            Err(_) => {
                let _ = fs::remove_file(&staged);
                old
            }
        }
    }

    fn clear(self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// A path for a new start marker in `home`, its directory made.
fn new_marker_path(home: &Home) -> io::Result<PathBuf> {
    let dir = home.root().join(MARKERS);
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    let nonce: [u8; 8] = draw(&mut OsEntropy).map_err(io::Error::other)?;
    let name: String = nonce.iter().map(|b| format!("{b:02x}")).collect();

    Ok(dir.join(format!("{name}.marker")))
}

/// Writes each of `transcripts` on its own line to a new file at `path`
/// only its owner can read.
fn write_owner_only(path: &Path, transcripts: &[PathBuf]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    for t in transcripts {
        writeln!(file, "{}", t.display())?;
    }
    file.sync_all()
}

/// Audits through `audit`, under `operation`, the remainder each MCP
/// server that stopped without clearing its start marker left of its
/// transcripts, and clears the marker; one whose server still runs is
/// left (REC-13, I6). Returns how many remainders it audited.
pub(crate) fn count_stopped(
    home: &Home,
    operation: &'static str,
    audit: &dyn Fn(&Occurrence),
) -> usize {
    let Ok(listing) = fs::read_dir(home.root().join(MARKERS)) else {
        return 0;
    };
    let mut audited = 0;
    for entry in listing.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "marker") {
            continue;
        }
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        // A server that still runs holds its marker's lock.
        if file.try_lock().is_err() {
            continue;
        }
        let transcripts: Vec<PathBuf> = fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .map(PathBuf::from)
            .collect();
        for name in remainders(home, transcripts.iter()) {
            audit(&remainder(&name, operation));
            audited += 1;
        }
        let _ = fs::remove_file(&path);
    }

    audited
}

/// The transcripts a running MCP server other than the one that reads
/// `own` holds a session binding for.
fn served_elsewhere(home: &Home, own: &[PathBuf]) -> BTreeSet<PathBuf> {
    served(home)
        .into_iter()
        .filter(|path| !own.contains(path))
        .collect()
}

/// The start markers of the MCP servers, as `parinn verify` reads them:
/// behind this seam, so a test sets them out (ENG-03).
pub(crate) trait Markers {
    /// Every file in the markers' directory; none without one.
    fn list(&self) -> Vec<PathBuf>;
    /// What the marker at `path` names while its server holds its lock;
    /// none for a marker whose lock is free or that cannot be read. It
    /// only tries the lock, never waits for it.
    fn held(&self, path: &Path) -> Option<String>;
}

/// The start markers in a home's markers' directory.
struct HomeMarkers(PathBuf);

impl Markers for HomeMarkers {
    fn list(&self) -> Vec<PathBuf> {
        fs::read_dir(&self.0)
            .map(|listing| listing.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    }

    /// The marker is opened as ingest opens a transcript, so a link
    /// is not followed and a FIFO not waited on (ENG-03), and what it
    /// names is read from the file whose lock was tried.
    fn held(&self, path: &Path) -> Option<String> {
        let file = ingest::read::regular_file(path).ok()?;
        if file.try_lock().is_ok() {
            return None;
        }

        Some(io::read_to_string(file).unwrap_or_default())
    }
}

/// The transcripts the running MCP servers ingest: those their start
/// markers name while the server holds the marker's lock (ADM-09,
/// REC-13). A marker a stopped server left names none.
pub(crate) fn served(home: &Home) -> Vec<PathBuf> {
    served_by(&HomeMarkers(home.root().join(MARKERS)))
}

/// The transcripts the held start markers of `markers` name.
pub(crate) fn served_by(markers: &dyn Markers) -> Vec<PathBuf> {
    markers
        .list()
        .iter()
        .filter(|path| path.extension().is_some_and(|e| e == "marker"))
        .filter_map(|path| markers.held(path))
        .flat_map(|named| named.lines().map(PathBuf::from).collect::<Vec<_>>())
        .collect()
}

#[cfg(test)]
#[path = "capture/failure/tests.rs"]
mod failure_tests;
#[cfg(test)]
mod tests;
