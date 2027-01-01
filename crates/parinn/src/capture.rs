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
//!   server to find each tool call's run by (PRV-14). A call found while
//!   lines are left to read has them read at once ([`passes`]), as one of
//!   them may carry its tool-use id too. The server then
//!   joins each of its runs whose join its principal asked for, and the
//!   subagents under it (LANE-23, [`join`]).
//! - While capture is off it does none of this, and the server serves no
//!   run (ADM-02).
//! - When it stops, it audits each transcript it left short of its end
//!   under `ingest_remainder_left`, closes its run seats' open segments
//!   (REC-19) and clears its start marker. A server killed first leaves
//!   the marker, which the next MCP server or `parinn ingest` finds, and
//!   audits the remainder for it ([`count_stopped`]).
//!
//! The MCP server's start marker is a file in the home's `mcp`
//! directory naming the transcripts its server ingests and the run seats
//! whose keys it holds ([`marker`]), which the server holds a file lock
//! on while it runs: one whose lock a reader can take was left by a
//! server that stopped without clearing it (NFR-02's start marker, of the
//! MCP server).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::purge::erased::addresses;
use crate::{index_gaps, merge};
use administration::home::Home;
use allowed_root::{Access, AllowedRoots};
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use ingest::live::{RunSeats, ingest_live};
use ingest::run::RunKey;
use ingest::{IngestError, Ingested};
use key::random::{OsEntropy, draw};
use marker::Named;
use record::id::WriterId;
use redaction::Redactor;
use serde_json::Value;
use store::Store;

mod join;
mod marker;
mod passes;
mod state;
mod tried;
use state::CaptureState;
use tried::Tried;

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
/// id its ingest read, its passes over the transcripts, whether it holds
/// a session binding, whether capture is off, and whether it should stop.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    tool_uses: Mutex<BTreeMap<String, BTreeSet<String>>>,
    passes: passes::Passes,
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

impl Finder {
    /// Whether ingest read a line carrying `tool_use_id`, and every line
    /// written by then, one of which may be another run's that carries it
    /// too (PRV-14). Where lines are left it asks once for a pass that reads
    /// them, and keeps in `asked` which one came before it: under runs that
    /// write all the time, a line is always left.
    fn told(&self, tool_use_id: &str, asked: &mut Option<u64>) -> bool {
        if self.0.runs_of(tool_use_id).is_empty() {
            return false;
        }
        let passes = &self.0.passes;
        if asked.is_some_and(|number| passes.read_since(number)) || !passes.unread() {
            return true;
        }
        asked.get_or_insert_with(|| passes.ask());

        false
    }
}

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
        let mut asked = None;
        loop {
            let told = self.told(tool_use_id, &mut asked);
            let waited = started.elapsed();
            if told || waited >= wait {
                // Read after the passes were: what they read is in it.
                return (self.0.runs_of(tool_use_id), waited);
            }
            std::thread::sleep(LOOK);
        }
    }
}

/// The name of the run `key` names, as the log and a tool call's
/// finding give it: its harness session, and the harness's agent id for
/// a subagent's run.
pub(crate) fn run_name(key: &RunKey) -> String {
    key.name()
}

/// One bound harness session: its main run's transcript, resolved.
#[derive(Debug, Clone)]
struct Bound {
    main: PathBuf,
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
    asks: join::Asks,
    /// The transcripts the last pass failed to read, in a way the next
    /// read may mend.
    unread: BTreeSet<PathBuf>,
    /// What it has read of the record to record run ends (LMK-01).
    ends: run_ends::RunEnds,
    marker: Option<StartMarker>,
    /// When the start marker could last not be written.
    unmarked: Tried,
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
        self.start_with(run_ends::RunEnds::default())
    }

    /// [`Capture::start`], its deadlines those of `ends`. Past the first
    /// of them it takes at most one line more: the first poll goes on
    /// from there.
    fn start_with(self, ends: run_ends::RunEnds) -> Running {
        let mut running = Running {
            capture: self,
            seats: RunSeats::default(),
            sessions: Vec::new(),
            transcripts: BTreeMap::new(),
            refused: BTreeSet::new(),
            unscanned: BTreeSet::new(),
            waiting: BTreeSet::new(),
            asks: join::Asks::default(),
            unread: BTreeSet::new(),
            ends,
            marker: None,
            unmarked: Tried::default(),
            state: CaptureState::default(),
            untaken: false,
            closed: now_instant(),
            close_every: SEGMENT_EVERY,
        };
        running.begin_asks();
        if running.bind() {
            // Run ends wait for the first poll after the server answers: the
            // first record reads what the record already holds of its harness
            // sessions' runs, which must not delay the first answer (I9). Nor
            // must a long transcript: the poll reads on where a cut read ends.
            let passed = (running.ends.deadline)(run_ends::START_WITHIN);
            running.read_pass(&passed);
        }

        running
    }
}

impl Running {
    /// Runs live ingest until told to stop, then audits what it left,
    /// closes its run seats' segments and clears its start marker.
    pub(crate) fn run(mut self) {
        while !self.capture.shared.stopping() {
            self.capture.shared.passes.rest(POLL);
            self.look();
        }
        self.stop();
    }

    fn audit(&self, occurrence: &Occurrence) {
        self.audited(occurrence);
    }

    /// Audits each of `occurrences`, the audit log read once for many
    /// (NFR-04).
    fn audit_all(&self, occurrences: &[Occurrence]) {
        let noted = Log::new(self.capture.home.audit()).append_all(occurrences, self.now());
        let what = format!("audit all {} findings of a live ingest", occurrences.len());
        crate::logged(&what, noted);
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
            let Ok(listing) = fs::read_dir(ingest::run::subagents(&bound.main)) else {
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

    /// Ingests what each transcript gained, takes up the asks for its runs
    /// to join a room (LANE-23), then looks for run ends. A
    /// run may write its last lines after this pass read its transcript,
    /// and the line that ends it be read later in the same pass, so a run
    /// end is recorded only when the look after the next pass finds it
    /// too (LMK-01). No look follows a pass that was the first to fail to
    /// read a transcript, whose last lines the next pass may read. A pass
    /// ends early once the server stops, so the stop gets its time.
    fn poll(&mut self) {
        let shared = Arc::clone(&self.capture.shared);
        let read = self.read_pass(&|| shared.stopping());
        self.take_up_asks();
        if read && self.ends.ready() {
            let passed = (self.ends.deadline)(run_ends::LOOK_WITHIN);
            self.record_run_ends(run_ends::TRIED_AGAIN, &passed);
        }
        if self.closed.elapsed() >= self.close_every {
            self.close_segments();
            self.closed = now_instant();
        }
    }

    /// [`read_transcripts`](Self::read_transcripts), as a pass the calls
    /// wait for (PRV-14), once it is complete ([`is_complete`]).
    fn read_pass(&mut self, passed: &dyn Fn() -> bool) -> bool {
        let shared = Arc::clone(&self.capture.shared);
        let unscanned = self.unscanned.clone();
        let mains = self.sessions.iter().map(|b| b.main.clone()).collect();
        let pass = shared.passes.begin(mains);
        let read = self.read_transcripts(passed);
        if is_complete(read, &unscanned, &self.unscanned) {
            shared.passes.complete(pass);
        }

        read
    }

    /// Ingests what each transcript gained, and reads the tool-use ids
    /// of the lines it read. Whether the pass counts as read: each
    /// transcript that failed in a way the next read may mend had failed
    /// in the pass before too. One that fails twice in a row holds nothing
    /// back, or one that never reads would hold back every run end; its
    /// failures are audited. Once a deadline has `passed` it reads no
    /// further, which is no failure, but the pass does not count as read:
    /// a transcript cut short may hold a run's last lines. One not read
    /// to a result still counts as failed if it failed in the pass before.
    fn read_transcripts(&mut self, passed: &dyn Fn() -> bool) -> bool {
        let transcripts = self.transcripts();
        for path in &transcripts {
            self.transcripts.entry(path.clone()).or_insert(0);
        }
        self.leave_start_marker(&transcripts);
        // Each read leaves its ingest marker at the time it reads (ADM-09),
        // and holds a fork's line only for a transcript another server
        // holds a session binding for (REC-04).
        let inputs = ingest::Inputs {
            now_ms: self.now().saturating_mul(1000),
            served: served_elsewhere(&self.capture.home, &transcripts),
            ..self.capture.inputs.clone()
        };
        let failed = transcripts.iter().filter(|t| self.unread.contains(*t));
        let (mut unread, mut cut) = (failed.cloned().collect::<BTreeSet<_>>(), false);
        for path in &transcripts {
            if passed() {
                cut = true;
                break;
            }
            let held = self.seats.count();
            let read = ingest_live(
                &self.capture.home,
                path,
                &self.capture.redactor,
                &inputs,
                &mut self.seats,
                self.capture.limit,
                &mut OsEntropy,
                passed,
            );
            // A run this read started is in the record by now, so its run
            // seat is named at once. A start marker that cannot be written
            // is tried again by a later poll, above.
            if self.seats.count() != held {
                self.leave_start_marker(&transcripts);
            }
            if read.is_ok() {
                self.waiting.remove(path);
            }
            if !matches!(read, Err(IngestError::DeadlinePassed)) {
                unread.remove(path);
            }
            match read {
                Ok(Some(ingested)) => {
                    self.ends.due = true;
                    cut |= ingested.cut;
                    self.audit_ingested(&ingested);
                }
                Ok(None) => {}
                Err(IngestError::DeadlinePassed) => cut = true,
                Err(e) => {
                    if self.failed(path, &e) {
                        unread.insert(path.clone());
                    }
                }
            }
            cut |= self.read_line_fields(path, passed);
        }
        let read = !cut && unread.is_subset(&self.unread);
        self.unread = unread;

        read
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
    /// ingest` is audited once until it is ingested again (REC-07). What
    /// one stopped part way recorded is audited first, and what else
    /// failed: the next read goes on past it (I6).
    /// Whether it may hold lines that this read missed and the next one
    /// takes.
    fn failed(&mut self, path: &Path, e: &IngestError) -> bool {
        let mut stopped = e;
        if let IngestError::Partial {
            report,
            source,
            other_failures,
            ..
        } = e
        {
            // The next read may find nothing more, and look for no run end.
            self.ends.due = true;
            self.audit_ingested(report);
            stopped = source;
            for failure in other_failures {
                crate::logged("report what an ingest recorded", Err::<(), _>(failure));
                self.audit(&ingest_failed(failure.cause()));
            }
        }
        match stopped {
            e if e.position_moved() => return true,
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
            _ => {
                self.audit(&ingest_failed(stopped.cause()));
                return true;
            }
        }

        false
    }

    /// Audits what one live ingest found: each redaction, unparsed line,
    /// format drift, new generation, witnessed repeat, refused or unchecked
    /// repeat of a purged line, hold begun and line released (I6).
    fn audit_ingested(&self, ingested: &Ingested) {
        let mut found = Vec::new();
        for rule in ingested.redactions.iter() {
            found.push(keyed(
                Kind::Redacted,
                Counter::Redacted,
                "redacted by rule",
                rule,
            ));
        }
        for _ in 0..ingested.scan_limited {
            found.push(crate::scan_limited_occurrence("mcp"));
        }
        for _ in 0..ingested.unparsed {
            found.push(Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::EventsUnparsed,
                operation: "mcp",
                detail: "stored a transcript line it cannot parse as an unparsed event",
            });
        }
        for drift in &ingested.drifts {
            found.push(keyed(
                Kind::Rejected,
                Counter::FormatDrift,
                "format drift",
                drift,
            ));
        }
        if ingested.new_generation {
            found.push(keyed(
                Kind::Truncated,
                Counter::NewTranscriptGeneration,
                "new transcript generation of",
                &ingested.name,
            ));
        }
        for _ in 0..ingested.witnessed_repeats {
            found.push(keyed(
                Kind::Coalesced,
                Counter::WitnessedRepeatRecorded,
                "witnessed line repeating another transcript recorded as its own event in",
                &ingested.name,
            ));
        }
        let addresses = addresses(&ingested.possible_copies);
        found.extend(crate::sourcing::purged_lines(ingested, "mcp", &addresses));
        if ingested.hold_started {
            found.push(keyed(
                Kind::Truncated,
                Counter::RepeatHeld,
                "repeated lines held at an ingest marker in",
                &ingested.name,
            ));
        }
        for _ in 0..ingested.released {
            found.push(keyed(
                Kind::TimedOut,
                Counter::RepeatReleased,
                "repeated line released into its own run in",
                &ingested.name,
            ));
        }
        for unread in &ingested.unread_sources {
            let why = unread.why.as_str();
            tracing::warn!(error = why, "read a sibling transcript");
            found.push(crate::sourcing::unread_occurrence("mcp", &unread.name));
        }
        self.audit_all(&found);
        self.audit_index_gaps(ingested);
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

    /// Reads what the harness wrote before it closed the input, and records
    /// the run ends that come with it (LMK-01); nothing while capture is off
    /// (ADM-02).
    fn read_to_the_end(&mut self) {
        let passed = (self.ends.deadline)(run_ends::STOP_WITHIN);
        // What the harness wrote, and its end observation, before it
        // closed the input: the harness sessions' runs end with them (LMK-01).
        if !self.bind() {
            return;
        }
        // Nothing reads after this: the second pass takes in what was
        // written during the first. Cut short, or with a transcript that
        // did not fail in the last poll failing in it, it may have missed
        // a run's last lines, and a run end would name too early a last
        // event for good (LMK-01). Then none is recorded: the run's last
        // span stays open until a later server of the harness session.
        let failed = self.unread.clone();
        self.read_transcripts(&passed);
        self.unread = failed;
        let read = self.read_transcripts(&passed);
        if !read && !self.sessions.is_empty() {
            tracing::warn!("a stopping server did not read every transcript: no run end recorded");
            self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::LiveIngestFailed,
                operation: "mcp",
                detail: run_ends::AT_STOP,
            });
        } else if !self.sessions.is_empty() {
            self.record_run_ends(run_ends::AT_STOP, &passed);
            // With no read between, a second look finds again each run
            // end the first left waiting; after a failure none is made.
            if self.ends.ready() {
                self.record_run_ends(run_ends::AT_STOP, &passed);
            }
        }
    }

    /// Audits each transcript left short of its end, closes the run
    /// seats' open segments, and clears the start marker.
    fn stop(mut self) {
        self.read_to_the_end();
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

/// Whether a pass read every line there was, `read` saying whether it
/// counts as read: no transcript's tool-use ids failed to scan, those
/// `unscanned` now, that did not fail `before` too. One that keeps failing
/// is audited and holds no call back (I9).
fn is_complete(read: bool, before: &BTreeSet<PathBuf>, unscanned: &BTreeSet<PathBuf>) -> bool {
    read && unscanned.is_subset(before)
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

/// The entry of a failed live ingest of the MCP server, `detail` saying
/// what of it failed.
fn ingest_failed(detail: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::LiveIngestFailed,
        operation: "mcp",
        detail,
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

/// The MCP server's start marker: a file of what it names, locked while
/// the server runs.
#[derive(Debug)]
struct StartMarker {
    path: PathBuf,
    named: Named,
    _file: fs::File,
}

/// A start marker that could not be written: the one left before, if
/// any, and why.
#[derive(Debug)]
struct Unwritten {
    old: Option<StartMarker>,
    why: io::Error,
}

impl StartMarker {
    /// A start marker in `home` naming `named`, written anew in place of
    /// `old`.
    fn leave(home: &Home, named: Named, old: Option<Self>) -> Result<Self, Unwritten> {
        let path = match &old {
            Some(marker) => marker.path.clone(),
            None => new_marker_path(home).map_err(|why| Unwritten { old: None, why })?,
        };
        let staged = path.with_extension("staged");
        let written = write_owner_only(&staged, &named.text()).and_then(|()| {
            let file = fs::OpenOptions::new().read(true).open(&staged)?;
            file.try_lock().map_err(io::Error::other)?;
            fs::rename(&staged, &path)?;
            Ok(file)
        });
        match written {
            Ok(file) => Ok(Self {
                path,
                named,
                _file: file,
            }),
            Err(why) => {
                let _ = fs::remove_file(&staged);
                Err(Unwritten { old, why })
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

/// Writes `text` to a new file at `path` only its owner can read.
fn write_owner_only(path: &Path, text: &str) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(text.as_bytes())?;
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
        let named = Named::read(&fs::read_to_string(&path).unwrap_or_default());
        for name in remainders(home, named.transcripts.iter()) {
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
    let named = named_by(markers).into_iter();

    named.flat_map(|named| named.transcripts).collect()
}

/// The writers of the run seats whose keys each running MCP server holds,
/// as its start marker names them, and how many run seats that start
/// marker names by no writer: one of each for each server.
pub(crate) fn held_run_seats(home: &Home) -> Vec<(Vec<WriterId>, usize)> {
    let named = named_by(&HomeMarkers(home.root().join(MARKERS))).into_iter();

    named.map(|named| (named.run_seats, named.unread)).collect()
}

/// What each held start marker of `markers` names.
fn named_by(markers: &dyn Markers) -> Vec<Named> {
    let listed = markers.list().into_iter();

    listed
        .filter(|path| path.extension().is_some_and(|e| e == "marker"))
        .filter_map(|path| Some(Named::read(&markers.held(&path)?)))
        .collect()
}

mod line_fields;
mod rounds;
mod run_ends;

#[cfg(test)]
#[path = "capture/failure/tests.rs"]
mod failure_tests;
#[cfg(test)]
mod tests;
