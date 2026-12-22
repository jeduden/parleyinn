//! The hook handlers (§9.1). `parinn hook <hook>` reads the hook input,
//! decodes it (SEC-16, REC-26) and holds what it observed at the
//! transcript's ingest marker (REC-19), within its hook budget (NFR-02).
//! It writes nothing to stderr and exits 0 on every path: a failure, a
//! panic or a handler past its budget among them, is audited and the
//! agent goes on (ENG-04, I9). A home it must refuse is left untouched
//! (I8).
//!
//! - Each handler leaves a start marker it clears when it finishes; one
//!   left past its hook's harness timeout is counted, once, by the next
//!   hook handler, the MCP server as it starts, or `parinn status`.
//! - A `SessionStart` hook observation is the harness session's session
//!   binding; one no MCP server took within 30 s is counted, once, by the
//!   next hook handler, `parinn status` or `parinn ingest`.
//! - The handler's work runs on a thread of its own, holding only what
//!   it owns, so the entry point answers within the hook budget whatever
//!   the work waits on.

use std::cell::Cell;
use std::fs;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use administration::home::Home;
use administration::repository::{device_name_secret, worktree_digest_of};
use allowed_root::{Access, AllowedRoots};
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use configuration::Sources;
use hook::input::HookInput;
use hook::{Decoded, Failure, Hook};
use key::KeyError;
use key::key_store::Entry;
use key::random::{OsEntropy, draw};
use key::signing::DeviceKey;
use record::commitment::{CommitmentKey, commit};
use redaction::Redactor;
use repository::UserGitConfig;
use serde_json::json;
use store::{Observation, PromptCommitment, Store, WorktreeDigest, WorktreeMatch};

use crate::{Context, EXIT_OK, settings};

mod held_ends;
mod tool_call;

/// How long a `SessionStart` hook observation's session binding waits
/// for an MCP server to take it before it counts as a failure (REC-19).
pub(crate) const BINDING_WAIT_SECS: u64 = 30;

/// How much of the hook budget a worktree match leaves for holding it
/// in the store: its read stops this long before the budget ends.
const WRITE_MARGIN: Duration = Duration::from_millis(20);

/// How long a hook handler the development build's seam hangs.
const HANG: Duration = Duration::from_secs(60);

/// The directory of start markers, in the home.
const MARKERS: &str = "hooks";

/// How the harness may say a harness session started; any other
/// `source` is recorded as `other`, so only these reach a structural
/// field.
const SOURCES: [&str; 5] = ["startup", "resume", "clear", "compact", "fork"];

/// `parinn hook <hook>`: runs the hook handler `name` names on the hook
/// input on stdin, writing at most its output to `stdout`.
pub(crate) fn hook_command(name: Option<&str>, ctx: &Context, stdout: &mut dyn Write) -> u8 {
    // A panic anywhere, the clock's or an audit's among them, stops
    // here (ENG-04).
    let _ = panic::catch_unwind(AssertUnwindSafe(|| run(name, ctx, stdout)));

    EXIT_OK
}

/// What `parinn hook` does, short of catching a panic.
#[expect(
    clippy::disallowed_methods,
    reason = "the hook budget is wall-clock time from the handler's start (NFR-02); \
              no derived artifact reads it (I10)"
)]
fn run(name: Option<&str>, ctx: &Context, stdout: &mut dyn Write) {
    let started = Instant::now();
    let Some(hook) = name.and_then(Hook::parse) else {
        audit_failure(ctx, "hook", Failure::UnknownHook);
        return;
    };
    let budget = ctx.hook_budget.unwrap_or_else(|| hook.budget());
    let deadline = started + budget;
    let home = ctx.home().ok().filter(|h| h.create().is_ok());
    let now = (ctx.clock)();
    let marker = home
        .as_ref()
        .and_then(|h| StartMarker::leave(h, hook, now).ok());
    if let Some(h) = &home {
        count_unfinished(h, now, marker.as_ref().map(|m| m.path.as_path()));
    }
    let wait = deadline.min(started + crate::HOOK_INPUT_WAIT);
    let read = match crate::hook_input(ctx, wait) {
        // An input still unread as the hook budget ends is the budget's.
        Err(Failure::Malformed) if now_instant() >= deadline => {
            return budget_exceeded(ctx, hook, marker);
        }
        read => read,
    };
    let answered = read.and_then(|text| {
        let job = Job {
            hook,
            text,
            home: home.clone().map(|h| {
                let sources = settings::sources(ctx, &h);
                (h, sources)
            }),
            os_home: ctx.home.as_deref().map(PathBuf::from),
            now,
            attended: ctx.attended,
            ancestry: ctx.ancestry,
            user_git_config: ctx.user_git_config.clone(),
            panics: ctx.hook_panics,
            hangs: ctx.hook_hangs,
            deadline,
        };
        job.within()
    });
    match answered {
        Ok(Some(out)) => {
            let _ = stdout.write_all(out.as_bytes());
        }
        Ok(None) => return budget_exceeded(ctx, hook, marker),
        Err(failure) => audit_failure(ctx, hook.operation(), failure),
    }
    if let Some(marker) = marker {
        marker.clear();
    }
}

/// Audits a `hook` handler that ran past its hook budget, answering
/// empty, and clears its start marker.
fn budget_exceeded(ctx: &Context, hook: Hook, marker: Option<StartMarker>) {
    let occurrence = Occurrence::Degraded {
        kind: Kind::TimedOut,
        counter: Counter::HookBudgetExceeded,
        operation: hook.operation(),
        detail: "hook handler ran past its hook budget and answered empty",
    };
    audit(ctx, &occurrence);
    if let Some(marker) = marker {
        marker.clear();
    }
}

/// Audits `failure` under `operation`. Nowhere to report an audit log
/// that takes no entry: the hook writes nothing to stderr. `parinn
/// status` and `parinn doctor` name what keeps the home from taking it.
/// What the device key read in the background found, for the worktree
/// digest (REC-28).
enum Keyed {
    Key(Box<DeviceKey>),
    /// The home holds no device key: no node started here.
    NoKey,
    /// The key store holds one that could not be read.
    Unread,
}

/// The device key the background read `received` found, none when the
/// home holds none; else how its worktree digest not kept is audited:
/// a key that does not read, or a read that did not end within the
/// hook budget (REC-28, I6).
fn keyed(
    received: Result<Keyed, RecvTimeoutError>,
) -> Result<Option<DeviceKey>, (Kind, &'static str)> {
    match received {
        Ok(Keyed::Key(device)) => Ok(Some(*device)),
        Ok(Keyed::NoKey) => Ok(None),
        Ok(Keyed::Unread) | Err(RecvTimeoutError::Disconnected) => Err((
            Kind::Failed,
            "worktree digest not kept: the device key could not be read",
        )),
        Err(RecvTimeoutError::Timeout) => Err((
            Kind::TimedOut,
            "worktree digest not kept: the device key was not read within the hook budget",
        )),
    }
}

/// How a worktree read that failed with `e` is audited, as the reason
/// its worktree digest is not kept; none for a `cwd` that is not there,
/// which resolves to no worktree (REC-28, I6).
fn unread_worktree(e: &repository::Error) -> Option<(Kind, &'static str)> {
    match e {
        repository::Error::Deadline => Some((
            Kind::TimedOut,
            "worktree digest not kept: the worktree was not read within the hook budget",
        )),
        repository::Error::Io { source, .. } if source.kind() == io::ErrorKind::NotFound => None,
        _ => Some((
            Kind::Failed,
            "worktree digest not kept: the worktree could not be read",
        )),
    }
}

fn audit_failure(ctx: &Context, operation: &'static str, failure: Failure) {
    audit(ctx, &failure.occurrence(operation));
}

/// Appends `occurrence` to the audit log, a panic while doing so caught.
fn audit(ctx: &Context, occurrence: &Occurrence) {
    let _ = panic::catch_unwind(AssertUnwindSafe(|| ctx.audit(occurrence)));
}

/// Everything a hook handler's work needs, owned, so it runs on a
/// thread of its own.
struct Job {
    hook: Hook,
    text: String,
    /// The checked home, with where its settings layers are; none for a
    /// home the core must refuse.
    home: Option<(Home, Sources)>,
    /// The OS user's home directory, which `~` in `transcript.roots`
    /// names.
    os_home: Option<PathBuf>,
    now: u64,
    /// Whether the attended mark is in the handler's environment.
    attended: bool,
    /// Reads the handler's process ancestry.
    ancestry: fn() -> Option<hook::ancestry::Ancestry>,
    /// The OS user's own git configuration, which a worktree match
    /// reads beside the clone's (REC-27); none when the home is unknown.
    user_git_config: Option<UserGitConfig>,
    /// A development build's seam: the handler panics.
    panics: bool,
    /// A development build's seam: the handler hangs.
    hangs: bool,
    /// When the hook budget ends.
    deadline: Instant,
}

impl Job {
    /// Runs the job on a thread of its own: its answer by its deadline,
    /// or none once the deadline passes first.
    fn within(self) -> Result<Option<String>, Failure> {
        let deadline = self.deadline;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(hook::guarded(|| self.run()));
        });
        match rx.recv_timeout(deadline.saturating_duration_since(now_instant())) {
            Ok(answer) => answer.map(Some),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    /// Decodes the hook input and records what it observed; its answer
    /// is empty, as no handler injects yet. A tool call's handler
    /// returns at once for a call that is no planned check's, reading no
    /// worktree and recording nothing (REC-27).
    fn run(self) -> Result<String, Failure> {
        if self.panics {
            crate::seam_panic();
        }
        if self.hangs {
            // Longer than any harness timeout: the harness kills it first.
            std::thread::sleep(HANG);
        }
        let decoded = hook::decode(self.hook, &self.text)?;
        let call = tool_call::Call::planned(self.hook, &decoded.input);
        let tool_hook = matches!(
            self.hook,
            Hook::PreToolUse | Hook::PostToolUse | Hook::PostToolUseFailure
        );
        if tool_hook && call.is_none() {
            return Ok(String::new());
        }
        if let Some((home, sources)) = &self.home {
            Recording::new(&self, home, sources).record(&decoded, call.as_ref());
        }

        let compacted =
            self.hook == Hook::SessionStart && decoded.input.source.as_deref() == Some("compact");

        Ok(self
            .home
            .as_ref()
            .filter(|_| compacted)
            .map_or_else(String::new, |(home, _)| crate::restore::of(home, self.now)))
    }
}

/// Now, for the hook budget's deadline.
#[expect(
    clippy::disallowed_methods,
    reason = "the hook budget is wall-clock time (NFR-02); no derived artifact reads it (I10)"
)]
fn now_instant() -> Instant {
    Instant::now()
}

/// One hook handler's recording, in a checked home.
struct Recording<'j> {
    job: &'j Job,
    home: &'j Home,
    sources: &'j Sources,
    log: Log,
}

impl<'j> Recording<'j> {
    fn new(job: &'j Job, home: &'j Home, sources: &'j Sources) -> Self {
        Self {
            job,
            home,
            sources,
            log: Log::new(home.audit()),
        }
    }

    fn audit(&self, occurrence: &Occurrence) {
        let _ = self.log.append(occurrence, self.job.now);
    }

    /// What is left of the hook budget.
    fn remaining(&self) -> Duration {
        self.job.deadline.saturating_duration_since(now_instant())
    }

    fn failed(&self, detail: &'static str) {
        self.audit(&Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::HookFailed,
            operation: self.job.hook.operation(),
            detail,
        });
    }

    /// Records what `decoded` observed: its format drift audited, every
    /// session binding left untaken counted, then the hook's own
    /// observation held at its transcript's ingest marker. A failure is
    /// audited and counted, and the hook still answers (I9).
    fn record(&self, decoded: &Decoded, call: Option<&tool_call::Call>) {
        let Err(unheld) = self.held(decoded, call) else {
            return;
        };
        match &unheld.cause {
            None => self.failed(unheld.detail),
            Some(cause) => self.audit(&Occurrence::Keyed {
                kind: Kind::Failed,
                counter: Counter::HookFailed,
                operation: self.job.hook.operation(),
                detail: unheld.detail,
                key: cause,
            }),
        }
    }

    /// Audits each of `texts` that reached the redaction scan limit
    /// (SEC-08, I6).
    fn audit_limited(&self, texts: usize) {
        for _ in 0..texts {
            self.audit(&crate::scan_limited_occurrence(self.job.hook.operation()));
        }
    }

    /// Audits the drift of `decoded`, described through `redactor`, and
    /// each part of it that reached the redaction scan limit (REC-26, SEC-08, I6).
    fn audit_drift(&self, decoded: &Decoded, redactor: &Redactor) {
        let Some(drift) = &decoded.drift else {
            return;
        };
        let limited = Cell::new(0);
        let described = drift.describe(&counting(redactor, &limited));
        self.audit_limited(limited.get());
        self.audit(&Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::FormatDrift,
            operation: self.job.hook.operation(),
            detail: "format drift",
            key: &described,
        });
    }

    /// [`Self::record`]'s work, failing with what could not be done.
    fn held(&self, decoded: &Decoded, call: Option<&tool_call::Call>) -> Result<(), Unheld> {
        let loaded = configuration::load(self.sources);
        // The redaction rules compile while the store opens, for the
        // patterns the settings layers name before any principal act is
        // read: most often the patterns in force (NFR-02).
        let guessed = configuration::resolve(&loaded.layers, &settings::accepted(&[]));
        let compiling = compile(extra_patterns(&guessed.settings));
        // The process ancestry is read meanwhile too, and the device key
        // that keys a worktree digest (REC-28).
        let reading =
            (self.job.hook == Hook::SessionStart).then(|| in_background(self.job.ancestry));
        let keying = (self.job.hook == Hook::SessionStart || call.is_some()).then(|| self.keying());
        // A handler leaves the store's log to the next opener: its
        // commit is durable already, and a checkpoint would cost it its
        // hook budget (NFR-02). A hook that holds nothing creates no
        // store: none holds an act or a binding to count yet.
        let holds_nothing = self.job.hook == Hook::PermissionRequest;
        let mut opened = (!holds_nothing || self.home.store().exists())
            .then(|| Store::open(&self.home.store()).and_then(Store::without_checkpoint_on_close))
            .transpose()
            .map_err(|_| "store could not be opened")?;
        let acts = opened
            .as_ref()
            .map(|store| settings::acts_in(self.home, store).unwrap_or_default())
            .unwrap_or_default();
        let in_force = settings::in_force_loaded(loaded, &acts);
        let settings = &in_force.resolved.settings;
        let patterns = extra_patterns(settings);
        // The rule set always compiles (the redaction crate's tests prove
        // it); were it not to, nothing could be written.
        let redactor = redactor_for(&patterns, compiling.recv_timeout(self.remaining()).ok())
            .ok_or("redaction rules could not be built")?;
        let limited = Cell::new(0);
        let redact = counting(&redactor, &limited);
        self.audit_drift(decoded, &redactor);
        if let Some(store) = opened.as_mut() {
            // A `SessionEnd` handler waits for no other process here: its
            // wait is left for holding its end observation.
            if self.job.hook == Hook::SessionEnd {
                // Unset, the handler is stopped at its hook budget.
                let _ = store.wait_at_most(Duration::ZERO);
            }
            held_ends::take(self.home, store, &|o| self.audit(o));
            count_untaken(store, self.job.now, &|o| self.audit(o));
        }
        let roots = settings.texts("transcript.roots");
        if call.is_some() || self.job.hook == Hook::SessionEnd {
            let held = match call {
                Some(call) => self.hold_match(opened, call, roots, keying, &redact),
                None => self.hold_end(opened, &decoded.input, roots, &redact),
            };
            self.audit_limited(limited.get());
            return held;
        }
        let input = &decoded.input;
        let (Some(session), Some(path)) = (&input.session_id, &input.transcript_path) else {
            return Ok(());
        };
        let ancestry = reading
            .and_then(|r| r.recv_timeout(self.remaining()).ok())
            .flatten();
        let observation = Observation {
            transcript_path: redact(path),
            cwd: redact(input.cwd.as_deref().unwrap_or_default()),
            source: input.source.as_deref().map(source_name),
            prompt_id: input.prompt_id.clone(),
            attended: self.job.attended,
            ancestry: ancestry.map(|a| (a.harnesses as u64, a.nested)),
            harness: ancestry.and_then(|a| a.harness),
            // Only a start observation keeps a digest (REC-28): no other
            // hook reads its worktree.
            worktree_digest: keying.and_then(|keying| {
                let root = self.worktree_root(Path::new(input.cwd.as_deref()?))?;
                self.digest(Some(keying), &root)
            }),
            ..self.pathless(session, self.offset(Path::new(path), roots), None)
        };
        let audited = limited.get();
        self.audit_limited(audited);
        let usable = !in_force.loaded.principal_layer_failed();
        let commitment = self.commitment(input, &redactor, usable);
        let held = match opened {
            Some(mut store) if !holds_nothing => store
                .hold_observation(&observation, commitment.as_ref())
                .map_err(|e| Unheld::caused("hook observation could not be held:", &e, &redact))
                .map(|(_, unordered)| self.unordered(unordered, &redact)),
            _ => Ok(()),
        };
        // The cause is redacted too; a limit it reached is counted.
        self.audit_limited(limited.get() - audited);
        held
    }

    /// The prompt commitment a `UserPromptSubmit` hook handler keeps of
    /// `input` through `redactor` (PRV-08): none while a settings layer
    /// fails (`usable` false), counted and audited as dropped; none for
    /// any other hook.
    fn commitment(
        &self,
        input: &HookInput,
        redactor: &Redactor,
        usable: bool,
    ) -> Option<PromptCommitment> {
        match (self.job.hook, usable) {
            (Hook::UserPromptSubmit, true) => committed(input, redactor),
            (Hook::UserPromptSubmit, false) if input.prompt_id.is_some() => {
                self.audit(&Occurrence::Degraded {
                    kind: Kind::Dropped,
                    counter: Counter::PromptCommitmentDropped,
                    operation: self.job.hook.operation(),
                    detail: "prompt commitment dropped while a settings layer fails",
                });
                None
            }
            _ => None,
        }
    }

    /// Reads the device key on a thread of its own, which sends it once
    /// read: none when the home holds none, or it cannot be read.
    fn keying(&self) -> mpsc::Receiver<Keyed> {
        let home = self.home.clone();
        in_background(
            move || match DeviceKey::fetch(home.key_store().as_ref(), &Entry::device()) {
                Ok(device) => Keyed::Key(Box::new(device)),
                Err(KeyError::Missing { .. }) => Keyed::NoKey,
                Err(_) => Keyed::Unread,
            },
        )
    }

    /// The root of the worktree `cwd` resolves to, read within the hook
    /// budget, the search stopping at the OS user's home; none when it
    /// resolves to no worktree, or not in time (REC-28).
    fn worktree_root(&self, cwd: &Path) -> Option<PathBuf> {
        let expired = self.reading_deadline();
        let reader = tool_call::OnDisk;
        let located = tool_call::Reader::resolve(&reader, cwd, &expired).and_then(|resolved| {
            tool_call::Reader::locate(&reader, &resolved, self.job.os_home.as_deref(), &expired)
        });
        match located {
            Ok(located) => located.map(|l| l.worktree),
            Err(e) => {
                if let Some((kind, detail)) = unread_worktree(&e) {
                    self.digest_not_kept(kind, detail);
                }
                None
            }
        }
    }

    /// Audits a worktree digest not kept as `kind`, saying why in
    /// `detail` (REC-28, I6).
    fn digest_not_kept(&self, kind: Kind, detail: &'static str) {
        self.audit(&Occurrence::Degraded {
            kind,
            counter: Counter::WorktreeDigestNotKept,
            operation: self.job.hook.operation(),
            detail,
        });
    }

    /// The worktree digest of the worktree whose root is `root`, keyed
    /// under the secret derived from the device key `keying` sends
    /// within the hook budget (REC-28, LANE-02): none with no key, and
    /// none, counted and audited, when the key is not read or not in time.
    fn digest(&self, keying: Option<mpsc::Receiver<Keyed>>, root: &Path) -> Option<WorktreeDigest> {
        let device = match keyed(keying?.recv_timeout(self.remaining())) {
            Ok(device) => device?,
            Err((kind, detail)) => {
                self.digest_not_kept(kind, detail);
                return None;
            }
        };
        Some(WorktreeDigest {
            digest: worktree_digest_of(&device_name_secret(&device), root),
            key: device.public().fingerprint().to_hex(),
        })
    }

    /// Whether the part of the hook budget left for reading has passed:
    /// what is left once a read ends is the store's (NFR-02).
    fn reading_deadline(&self) -> impl Fn() -> bool + use<> {
        let until = self.job.deadline.checked_sub(WRITE_MARGIN);
        move || until.is_none_or(|until| now_instant() >= until)
    }

    /// Holds the worktree match of `call`, a `Bash` call on a planned
    /// check's grammar, in `store`: read in the worktree the `cwd` of
    /// the `SessionStart` hook observation an MCP server took as the
    /// harness session's session binding names, at its transcript's
    /// ingest marker
    /// (REC-27, SEC-18). A call that is no planned check's holds
    /// nothing, a list path that leaves the repository audited; an
    /// `unknown` is audited with its reason (I6). A store that fails
    /// is audited with its cause, through `redact` (ENG-04).
    fn hold_match(
        &self,
        store: Option<Store>,
        call: &tool_call::Call,
        roots: &[String],
        keying: Option<mpsc::Receiver<Keyed>>,
        redact: &dyn Fn(&str) -> String,
    ) -> Result<(), Unheld> {
        let mut store = store.ok_or("store could not be opened")?;
        let binding = store
            .taken_session_start(call.harness_session)
            .map_err(|e| Unheld::caused("taken session binding could not be read:", &e, redact))?;
        let bound = binding.as_ref().map(|h| &h.observation);
        let expired = self.reading_deadline();
        let decided = tool_call::decide(
            call,
            &tool_call::Reading {
                worktree: bound.map(|o| Path::new(o.cwd.as_str())),
                ceiling: self.job.os_home.as_deref(),
                git_config: self.job.user_git_config.as_ref(),
                deadline: &expired,
                reader: &tool_call::OnDisk,
            },
        );
        let (found, why, root) = match decided {
            tool_call::Decided::Match(found, why, root) => (found, why, root),
            tool_call::Decided::NotPlanned { refused } => {
                if refused {
                    self.audit(&Occurrence::Degraded {
                        kind: Kind::Rejected,
                        counter: Counter::PathOutsideAllowedRoots,
                        operation: self.job.hook.operation(),
                        detail: "list of checks path outside the repository",
                    });
                }
                return Ok(());
            }
        };
        if let Some(why) = why {
            self.audit(&why.occurrence(self.job.hook.operation()));
        }
        let offset = bound.and_then(|o| self.offset(Path::new(&o.transcript_path), roots));
        let observation = Observation {
            worktree_digest: root.and_then(|root| self.digest(keying, &root)),
            ..self.pathless(call.harness_session, offset, Some(found))
        };
        store
            .hold_observation(&observation, None)
            .map_err(|e| Unheld::caused("worktree match could not be held:", &e, redact))
            .map(|(_, unordered)| self.unordered(unordered, redact))
    }

    /// Holds the end observation of the harness session `input` names
    /// (REC-28): its harness session alone, never the hook input's
    /// `reason`, `cwd` or transcript path, placed, as a worktree match
    /// is, by the transcript its session binding names; with no binding,
    /// unplaced. When another process keeps the store locked past the
    /// hook budget, the end observation is held beside it with no hook
    /// order, for a later opener to take. A store that fails is audited
    /// with its cause, through `redact` (ENG-04).
    fn hold_end(
        &self,
        store: Option<Store>,
        input: &HookInput,
        roots: &[String],
        redact: &dyn Fn(&str) -> String,
    ) -> Result<(), Unheld> {
        let session = input
            .session_id
            .as_deref()
            .ok_or("end observation not held: its hook input names no harness session")?;
        let mut store = store.ok_or("store could not be opened")?;
        let binding = store
            .taken_session_start(session)
            .map_err(|e| Unheld::caused("taken session binding could not be read:", &e, redact))?;
        let offset = binding
            .as_ref()
            .and_then(|h| self.offset(Path::new(&h.observation.transcript_path), roots));
        let observation = self.pathless(session, offset, None);
        // Half the time left is the wait, the rest holding it beside the
        // store takes.
        let wait = self.job.deadline.saturating_duration_since(now_instant()) / 2;
        let held = store
            .wait_at_most(wait)
            .and_then(|()| store.hold_observation(&observation, None));
        match held {
            Ok((_, unordered)) => {
                self.unordered(unordered, redact);
                Ok(())
            }
            Err(e) if e.is_busy() => {
                held_ends::leave(self.home, &observation).map_err(|left| {
                    Unheld::caused("end observation could not be held:", &left, redact)
                })?;
                self.unordered(Some(e), redact);
                Ok(())
            }
            Err(e) => Err(Unheld::caused(
                "end observation could not be held:",
                &e,
                redact,
            )),
        }
    }

    /// Counts and audits, with its cause through `redact`, why a held
    /// observation keeps no hook order (REC-28, I6, ENG-04).
    fn unordered(&self, unordered: Option<store::StoreError>, redact: &dyn Fn(&str) -> String) {
        if let Some(e) = unordered {
            let why = Unheld::caused("hook order not taken:", &e, redact);
            self.audit(&Occurrence::Keyed {
                kind: Kind::Failed,
                counter: Counter::HookOrderNotTaken,
                operation: self.job.hook.operation(),
                detail: why.detail,
                key: why.cause.as_deref().unwrap_or_default(),
            });
        }
    }

    /// This hook's observation of `session` keeping no path (PRV-08):
    /// the transcript's size `offset` alone places it, and its run is
    /// the harness session's; a tool call's holds its worktree match
    /// `found`. The store sets its hook order as it holds it (REC-28).
    fn pathless(
        &self,
        session: &str,
        offset: Option<u64>,
        found: Option<WorktreeMatch>,
    ) -> Observation {
        Observation {
            hook: self.job.hook.name().to_owned(),
            harness_session: session.to_owned(),
            offset,
            transcript_path: String::new(),
            cwd: String::new(),
            source: None,
            prompt_id: None,
            attended: false,
            ancestry: None,
            harness: None,
            at: self.job.now,
            hook_order: None,
            worktree_digest: None,
            worktree_match: found,
        }
    }

    /// The size of the transcript at `path` when its hook fired: where
    /// the observation is held. None, audited, when it lies outside the
    /// transcript roots or cannot be read; nothing is read of it. A path
    /// that cannot even be looked at (a name below a file, a link loop,
    /// no right to search a directory) is a failure, not a refusal: it
    /// names nothing outside the roots (OPS-01).
    fn offset(&self, path: &Path, roots: &[String]) -> Option<u64> {
        if let Err(e) = fs::symlink_metadata(path)
            && e.kind() != io::ErrorKind::NotFound
        {
            self.failed("transcript path could not be read");
            return None;
        }
        let os_home = self.job.os_home.as_deref();
        let allowed = roots.iter().fold(AllowedRoots::default(), |allowed, root| {
            allowed.with(&allowed_root::expand_home(root, os_home), Access::Read)
        });
        let Ok(resolved) = allowed.resolve(path, Access::Read) else {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Rejected,
                counter: Counter::PathOutsideAllowedRoots,
                operation: self.job.hook.operation(),
                detail: "path outside allowed roots",
            });
            return None;
        };
        self.size(fs::metadata(resolved.path()).map(|meta| meta.len()))
    }

    /// The transcript size `read` found: none, audited, when it could
    /// not be read; 0 for one not written yet.
    fn size(&self, read: io::Result<u64>) -> Option<u64> {
        match read {
            Ok(len) => Some(len),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(0),
            Err(_) => {
                self.failed("transcript path could not be read");
                None
            }
        }
    }
}

/// Why a hook handler held nothing, which it audits: its fixed detail,
/// and the cause of the error behind it when one is kept (ENG-04).
#[derive(Debug, PartialEq, Eq)]
struct Unheld {
    detail: &'static str,
    /// The cause, redacted, each character an audit entry's key cannot
    /// hold made `_` (ENG-05).
    cause: Option<String>,
}

impl From<&'static str> for Unheld {
    fn from(detail: &'static str) -> Self {
        Self {
            detail,
            cause: None,
        }
    }
}

/// How many characters of a cause an audit entry keeps.
const CAUSE_CHARS: usize = 120;

impl Unheld {
    /// `detail`, caused by `e`: its text through `redact`, then held to
    /// the characters an audit entry's key may hold, at most
    /// [`CAUSE_CHARS`] of them, so the entry shows it (ENG-04, ENG-05).
    fn caused(
        detail: &'static str,
        e: &dyn std::fmt::Display,
        redact: &dyn Fn(&str) -> String,
    ) -> Self {
        let cause = redact(&e.to_string())
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "_.:-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .take(CAUSE_CHARS)
            .collect();

        Self {
            detail,
            cause: Some(cause),
        }
    }
}

/// The redaction rules [`compile`] built, with the patterns they were
/// built for; none when they did not compile.
type Compiled = (Vec<String>, Option<Redactor>);

/// The principal's redaction patterns `settings` names.
fn extra_patterns(settings: &configuration::Settings) -> Vec<String> {
    settings.texts("redaction.extra_patterns").to_vec()
}

/// Runs `work` on a thread of its own, which sends what it gives once
/// done.
fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx
}

/// Compiles the redaction rules with `patterns` on a thread of its own,
/// which sends them once built.
fn compile(patterns: Vec<String>) -> mpsc::Receiver<Compiled> {
    in_background(move || {
        let redactor = Redactor::new(&patterns).ok().map(|(r, _)| r);
        (patterns, redactor)
    })
}

/// The redaction rules with `patterns`: those `compiled` holds when
/// they were built for `patterns`, else built now; none when they do
/// not compile.
fn redactor_for(patterns: &[String], compiled: Option<Compiled>) -> Option<Redactor> {
    match compiled {
        Some((built_for, Some(redactor))) if built_for == patterns => Some(redactor),
        _ => Redactor::new(patterns).ok().map(|(r, _)| r),
    }
}

/// `redactor` as a function of text to its redacted text, adding one to
/// `limited` for each text that reaches the redaction scan limit.
fn counting<'a>(redactor: &'a Redactor, limited: &'a Cell<usize>) -> impl Fn(&str) -> String + 'a {
    move |text| {
        let redacted = redactor.redact_text(text);
        limited.set(limited.get() + usize::from(redacted.limited));
        redacted.text
    }
}

/// The prompt commitment of `input`'s prompt, redacted by `redactor`,
/// under its own random 256-bit key; none without a `prompt_id`, a
/// prompt or the key's randomness (PRV-08).
fn committed(input: &HookInput, redactor: &Redactor) -> Option<PromptCommitment> {
    let (Some(session), Some(prompt_id), Some(prompt)) =
        (&input.session_id, &input.prompt_id, &input.prompt)
    else {
        return None;
    };
    let key = CommitmentKey::from_bytes(draw(&mut OsEntropy).ok()?);
    let commitment = commit(&key, &json!(redactor.redact_text(prompt).text)).ok()?;

    Some(PromptCommitment {
        harness_session: session.clone(),
        prompt_id: prompt_id.clone(),
        key,
        commitment,
        used: false,
    })
}

/// `source` as a structural field: one of [`SOURCES`], else `other`.
fn source_name(source: &str) -> String {
    if SOURCES.contains(&source) {
        source.to_owned()
    } else {
        "other".to_owned()
    }
}

/// Takes into `store` each end observation a hook handler held beside
/// it (REC-28).
pub(crate) fn take_held_ends(home: &Home, store: &mut Store, audit: &dyn Fn(&Occurrence)) {
    held_ends::take(home, store, audit);
}

/// Counts, once each, every `SessionStart` hook observation in `store`
/// whose session binding no MCP server took within 30 s of `now`,
/// auditing each through `audit` (REC-19, I6).
pub(crate) fn count_untaken(store: &mut Store, now: u64, audit: &dyn Fn(&Occurrence)) {
    let Ok(untaken) = store.untaken_bindings(now.saturating_sub(BINDING_WAIT_SECS)) else {
        return;
    };
    // Whether any server ever took a binding on this node tells a server
    // that never ran from one that ran and took none of these.
    let ever = store.binding_counts().is_ok_and(|(taken, _)| taken > 0);
    let detail = if ever {
        "no MCP server took the session binding within 30 s"
    } else {
        "no MCP server has taken a session binding on this node"
    };
    for held in untaken {
        if store.count_binding(held.id).unwrap_or(false) {
            audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::SessionBindingNotTaken,
                operation: "hook SessionStart",
                detail,
            });
        }
    }
}

/// A start marker (NFR-02): a file in the home's `hooks` directory,
/// named for its hook and a random nonce, holding when its handler
/// started.
#[derive(Debug)]
pub(crate) struct StartMarker {
    path: PathBuf,
}

impl StartMarker {
    /// Leaves the start marker of a `hook` handler started at `now`.
    fn leave(home: &Home, hook: Hook, now: u64) -> io::Result<Self> {
        let dir = home.root().join(MARKERS);
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&dir)?;
        let nonce: [u8; 8] = draw(&mut OsEntropy).map_err(io::Error::other)?;
        let name: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        let path = dir.join(format!("{}.{name}", hook.name()));
        // Written whole under a name readers skip, then renamed, so no
        // reader finds a marker without its time.
        let staged = dir.join(format!(".{}.{name}", hook.name()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&staged)?
            .write_all(now.to_string().as_bytes())?;
        fs::rename(&staged, &path)?;

        Ok(Self { path })
    }

    /// Clears it, as its handler finishes.
    fn clear(self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Counts and audits, once each, every start marker in `home` but
/// `own` left past its hook's harness timeout at `now` (NFR-02): the
/// reader that removes one counts it, so no two readers count one.
pub(crate) fn count_unfinished(home: &Home, now: u64, own: Option<&Path>) -> usize {
    let Ok(listing) = fs::read_dir(home.root().join(MARKERS)) else {
        return 0;
    };
    let log = Log::new(home.audit());
    let mut counted = 0;
    for entry in listing.flatten() {
        let path = entry.path();
        let staged = entry.file_name().to_string_lossy().starts_with('.');
        if staged || Some(path.as_path()) == own || !left_behind(&path, now) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            counted += 1;
            let occurrence = Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::HookUnfinished,
                operation: "hook",
                detail: "a hook handler the harness stopped left its start marker",
            };
            let _ = log.append(&occurrence, now);
        }
    }

    counted
}

/// Whether the start marker at `path` was left by a handler past its
/// hook's harness timeout at `now`: one whose name or time does not
/// parse counts as left.
fn left_behind(path: &Path, now: u64) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let hook = name.split('.').next().and_then(Hook::parse);
    let started = fs::read_to_string(path)
        .ok()
        .and_then(|t| t.trim().parse::<u64>().ok());
    match hook.zip(started) {
        Some((hook, started)) => now.saturating_sub(started) > hook.harness_timeout().as_secs(),
        None => true,
    }
}

/// The hook budget the development build's seam sets, in milliseconds.
#[must_use]
pub fn budget_override(millis: Option<&str>) -> Option<Duration> {
    millis
        .and_then(|m| m.parse::<u64>().ok())
        .map(Duration::from_millis)
}

#[cfg(test)]
pub(crate) mod tests;
