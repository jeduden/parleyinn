//! End observations held beside the store (REC-28): one whose
//! `SessionEnd` hook handler found the store locked past its hook budget
//! is written to a file of its own in the home, and the next opener takes
//! it into the store with no hook order, so it orders nothing. It keeps
//! only what the store would: the harness session, its place in the
//! transcript and when it was held (PRV-08).

use std::fmt::Display;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use administration::home::Home;
use audit::entry::{Counter, Kind, Occurrence};
use hook::input::HookInput;
use key::random::{OsEntropy, draw};
use serde_json::{Value, json};
use store::{Observation, Store};

use super::{Recording, Unheld, now_instant, redactor_for};

/// The directory of held end observations, in the home.
const DIR: &str = "held-ends";

impl Recording<'_> {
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
                leave(self.home, &observation).map_err(|left| {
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
}

/// Writes `end` to a file of its own, whole before any reader sees it.
pub(super) fn leave(home: &Home, end: &Observation) -> io::Result<()> {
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
    let text = json!({
        "harness_session": end.harness_session,
        "offset": end.offset,
        "at": end.at,
    });
    let mut file = options.open(&staged)?;
    file.write_all(text.to_string().as_bytes())?;
    file.sync_all()?;
    fs::rename(&staged, dir.join(name))
}

/// Takes each held end observation in `home` into `store`, removing its
/// file once held. It never waits for another process's write lock, as a
/// hook handler has its hook budget (NFR-02): at the first one it finds it
/// stops, and the rest wait for a later opener. A file that does
/// not read is set aside under a name no taker reads. Each failure but a
/// locked store's, which only waits, is counted and audited with its
/// cause through `audit` (I6). Two openers that take one at once hold it
/// twice, and neither copy orders anything.
pub(super) fn take(home: &Home, store: &mut Store, audit: &dyn Fn(&Occurrence)) {
    take_with(home, store, audit, &|path| fs::remove_file(path));
}

/// [`take`], removing each held file with `remove`.
pub(super) fn take_with(
    home: &Home,
    store: &mut Store,
    audit: &dyn Fn(&Occurrence),
    remove: &dyn Fn(&Path) -> io::Result<()>,
) {
    let failed = |detail, e: &dyn Display| failed(audit, detail, e);
    // An entry that cannot be listed fails the listing, never drops out.
    let listed = fs::read_dir(home.root().join(DIR))
        .and_then(|listing| listing.collect::<io::Result<Vec<_>>>());
    let listing = match listed {
        Ok(listing) => listing,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => return failed("held end observations could not be listed:", &e),
    };
    // Unset, a locked store is waited for, up to its usual wait.
    let _ = store.wait_at_most(Duration::ZERO);
    for entry in listing {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        match read(&path) {
            Ok(end) => match store.hold_unordered(&end) {
                Ok(_) => {
                    if let Err(e) = remove(&path) {
                        failed("held end observation taken but not removed:", &e);
                    }
                }
                Err(e) if e.is_busy() => break,
                Err(e) => failed("held end observation could not be held:", &e),
            },
            Err(e) => {
                failed("a held end observation does not read:", &e);
                // One left in place is read, and counted, again.
                if let Err(e) = fs::rename(&path, path.with_file_name(format!(".unread-{name}"))) {
                    failed("held end observation could not be set aside:", &e);
                }
            }
        }
    }
    let _ = store.wait_as_usual();
}

/// Audits `detail`, caused by `e`, through `audit`. The cause holds no
/// hook input, so the rules ParleyInn ships redact it (ENG-05).
fn failed(audit: &dyn Fn(&Occurrence), detail: &'static str, e: &dyn Display) {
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
        operation: "hook SessionEnd",
        detail: why.detail,
        key: why.cause.as_deref().unwrap_or_default(),
    });
}

/// The end observation the file at `path` holds.
fn read(path: &Path) -> io::Result<Observation> {
    let held: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let missing = |field| io::Error::new(io::ErrorKind::InvalidData, field);

    Ok(Observation {
        hook: hook::Hook::SessionEnd.name().to_owned(),
        harness_session: held["harness_session"]
            .as_str()
            .ok_or_else(|| missing("no harness_session"))?
            .to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: held["offset"].as_u64(),
        source: None,
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at: held["at"].as_u64().ok_or_else(|| missing("no at"))?,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    })
}
