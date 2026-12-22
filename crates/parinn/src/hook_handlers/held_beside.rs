//! Start and end observations held beside the store (REC-28): one whose
//! hook handler found the store locked past its hook budget is written to
//! a file of its own in the home, and the next opener takes it into the
//! store with no hook order, so it orders nothing. It keeps only what the
//! store would, redacted as the store's is (PRV-08). Until it is in the
//! store it waits outside the record, as a pending one does (ENG-42).

use std::error::Error;
use std::fmt::Display;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use administration::home::Home;
use audit::entry::{Counter, Kind, Occurrence};
use hook::input::HookInput;
use key::random::{OsEntropy, draw};
use serde_json::{Value, json};
use store::{Observation, Store, WorktreeDigest};

use super::{Recording, Unheld, now_instant, redactor_for};

/// The directory of the observations held beside the store, in the home.
const DIR: &str = "held-observations";

impl Recording<'_> {
    /// Whether intake of the observations held beside the store has used
    /// up its share of the hook budget, counted from this call.
    pub(super) fn intake_expiry(&self) -> impl Fn() -> bool + use<> {
        let until = intake_ends(now_instant(), self.job.deadline);
        move || now_instant() >= until
    }

    /// Holds the end observation of the harness session `input` names
    /// (REC-28): its harness session alone, never the hook input's
    /// `reason`, `cwd` or transcript path, placed, as a worktree match
    /// is, by the transcript its session binding names; with no binding,
    /// unplaced. When another process keeps the store locked past the
    /// hook budget, the end observation is held beside it with no hook
    /// order, for a later opener to take. A store that fails is audited
    /// with its cause, through `redact` (ENG-04).
    pub(super) fn hold_end(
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
        let store = store.ok_or("store could not be opened")?;
        let binding = store
            .taken_session_start(session)
            .map_err(|e| Unheld::caused("taken session binding could not be read:", &e, redact))?;
        let offset = binding
            .as_ref()
            .and_then(|h| self.offset(Path::new(&h.observation.transcript_path), roots));
        self.hold_or_leave(store, &self.pathless(session, offset, None), redact)
            .map_err(|e| Unheld::caused("end observation could not be held:", &e, redact))
    }

    /// Holds `observation` in `store` within what is left of the hook
    /// budget, or, when another process keeps the store locked past it,
    /// beside the store with no hook order, for a later opener to take.
    pub(super) fn hold_or_leave(
        &self,
        mut store: Store,
        observation: &Observation,
        redact: &dyn Fn(&str) -> String,
    ) -> Result<(), Box<dyn Error>> {
        // Half the time left is the wait, the rest holding it beside the
        // store takes.
        let wait = self.job.deadline.saturating_duration_since(now_instant()) / 2;
        let held = store
            .wait_at_most(wait)
            .and_then(|()| store.hold_observation(observation, None));
        match held {
            Ok((_, unordered)) => self.unordered(unordered, redact),
            Err(e) if e.is_busy() => {
                leave(self.home, observation)?;
                self.unordered(Some(e), redact);
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }
}

/// Writes `o` to a file of its own, whole before any reader sees it.
pub(super) fn leave(home: &Home, o: &Observation) -> io::Result<()> {
    let dir = home.root().join(DIR);
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    let nonce: [u8; 8] = draw(&mut OsEntropy).map_err(io::Error::other)?;
    let name: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    let staged = dir.join(format!(".{name}"));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let digest = o.worktree_digest.as_ref();
    let text = json!({
        "hook": o.hook,
        "harness_session": o.harness_session,
        "transcript_path": o.transcript_path,
        "cwd": o.cwd,
        "offset": o.offset,
        "source": o.source,
        "attended": o.attended,
        "harness_processes": o.ancestry.map(|(h, _)| h),
        "nested": o.ancestry.map(|(_, n)| n),
        "harness": o.harness,
        "at": o.at,
        "worktree_digest": digest.map(|d| &d.digest),
        "digest_key": digest.map(|d| &d.key),
    });
    let mut file = options.open(&staged)?;
    file.write_all(text.to_string().as_bytes())?;
    file.sync_all()?;
    fs::rename(&staged, dir.join(name))
}

/// The files of `home` each holding an observation whole: none while
/// no directory of them has been made.
fn files(home: &Home) -> io::Result<Vec<PathBuf>> {
    // An entry that cannot be listed fails the listing, never drops out.
    let listed = fs::read_dir(home.root().join(DIR))
        .and_then(|listing| listing.collect::<io::Result<Vec<_>>>());
    let listing = match listed {
        Ok(listing) => listing,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(listing
        .into_iter()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect())
}

/// Whether an observation held beside `home`'s store may wait to be
/// taken into it: one does, or they cannot be listed.
pub(super) fn waiting(home: &Home) -> bool {
    files(home).map_or(true, |files| !files.is_empty())
}

/// Takes each observation held beside `home`'s store into `store`: see
/// [`take_until`]. For a caller with no hook budget.
pub(super) fn take(home: &Home, store: &mut Store, audit: &dyn Fn(&Occurrence)) {
    take_until(home, store, audit, &|| false);
}

/// Takes each observation held beside `home`'s store into `store`,
/// removing its file once held, until `expired`: it is checked before each
/// file, and the rest wait for a later opener. It never waits for another
/// process's write lock, as a hook handler has its hook budget (NFR-02): at
/// the first one it finds it stops, and the rest wait too. A file that does
/// not read is set aside under a name no taker reads. Each failure but a
/// locked store's, which only waits, is counted and audited with its cause
/// through `audit` (I6). Two openers that take one at once hold it twice,
/// and neither copy orders anything.
pub(super) fn take_until(
    home: &Home,
    store: &mut Store,
    audit: &dyn Fn(&Occurrence),
    expired: &dyn Fn() -> bool,
) {
    take_with(home, store, audit, &|path| fs::remove_file(path), expired);
}

/// When intake, starting at `start`, has used up its share of a hook
/// budget ending at `deadline`: half of what is left, so the rest is the
/// handler's own record and restore block (NFR-02, I9).
pub(super) fn intake_ends(start: Instant, deadline: Instant) -> Instant {
    start + deadline.saturating_duration_since(start) / 2
}

/// [`take_until`], removing each held file with `remove`.
pub(super) fn take_with(
    home: &Home,
    store: &mut Store,
    audit: &dyn Fn(&Occurrence),
    remove: &dyn Fn(&Path) -> io::Result<()>,
    expired: &dyn Fn() -> bool,
) {
    let failed = |detail, e: &dyn Display| audit_failure(audit, "hook", detail, e);
    let files = match files(home) {
        Ok(files) => files,
        Err(e) => {
            return failed(
                "observations held beside the store could not be listed:",
                &e,
            );
        }
    };
    // Unset, a locked store is waited for, up to its usual wait.
    let _ = store.wait_at_most(Duration::ZERO);
    for path in files {
        if expired() {
            break;
        }
        match read(&path) {
            Ok(observation) => {
                // The audit entry names the hook whose observation it is.
                let operation = match observation.hook.as_str() {
                    "SessionStart" => hook::Hook::SessionStart.operation(),
                    _ => hook::Hook::SessionEnd.operation(),
                };
                let refused = |detail, e: &dyn Display| audit_failure(audit, operation, detail, e);
                match store.hold_unordered(&observation) {
                    Ok(_) => {
                        if let Err(e) = remove(&path) {
                            refused(
                                "observation held beside the store taken but not removed:",
                                &e,
                            );
                        }
                    }
                    Err(e) if e.is_busy() => break,
                    Err(e) => refused("observation held beside the store could not be taken:", &e),
                }
            }
            Err(e) => {
                failed("an observation held beside the store does not read:", &e);
                // One left in place is read, and counted, again.
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if let Err(e) = fs::rename(&path, path.with_file_name(format!(".unread-{name}"))) {
                    failed(
                        "observation held beside the store could not be set aside:",
                        &e,
                    );
                }
            }
        }
    }
    let _ = store.wait_as_usual();
}

/// Audits `detail` of `operation`, caused by `e`, through `audit`. The
/// cause holds no hook input, so the rules ParleyInn ships redact it
/// (ENG-05).
fn audit_failure(
    audit: &dyn Fn(&Occurrence),
    operation: &'static str,
    detail: &'static str,
    e: &dyn Display,
) {
    let redactor = redactor_for(&[], None);
    let redact = |text: &str| {
        redactor
            .as_ref()
            .map_or_else(String::new, |r| r.redact_text(text).text)
    };
    let why = Unheld::caused(detail, e, &redact);
    audit(&Occurrence::Keyed {
        kind: Kind::Failed,
        counter: Counter::HookFailed,
        operation,
        detail: why.detail,
        key: why.cause.as_deref().unwrap_or_default(),
    });
}

/// The start or end observation the file at `path` holds.
fn read(path: &Path) -> io::Result<Observation> {
    let held: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let missing = |field| io::Error::new(io::ErrorKind::InvalidData, field);
    let text = |key: &str| held[key].as_str().map(str::to_owned);
    let hook = [hook::Hook::SessionStart, hook::Hook::SessionEnd]
        .into_iter()
        .find(|h| held["hook"] == h.name())
        .ok_or_else(|| missing("no hook"))?;

    Ok(Observation {
        hook: hook.name().to_owned(),
        harness_session: text("harness_session").ok_or_else(|| missing("no harness_session"))?,
        transcript_path: text("transcript_path").unwrap_or_default(),
        cwd: text("cwd").unwrap_or_default(),
        offset: held["offset"].as_u64(),
        source: text("source"),
        prompt_id: None,
        attended: held["attended"].as_bool().unwrap_or_default(),
        ancestry: held["harness_processes"]
            .as_u64()
            .zip(held["nested"].as_bool()),
        harness: held["harness"].as_u64().and_then(|h| h.try_into().ok()),
        at: held["at"].as_u64().ok_or_else(|| missing("no at"))?,
        worktree_match: None,
        hook_order: None,
        worktree_digest: text("worktree_digest")
            .zip(text("digest_key"))
            .map(|(digest, key)| WorktreeDigest { digest, key }),
    })
}
