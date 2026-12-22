//! End observations held beside the store (REC-28): one whose
//! `SessionEnd` hook handler found the store locked past its hook budget
//! is written to a file of its own in the home, and the next opener takes
//! it into the store with no hook order, so it orders nothing. It keeps
//! only what the store would: the harness session, its place in the
//! transcript and when it was held (PRV-08).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use administration::home::Home;
use audit::entry::{Counter, Kind, Occurrence};
use key::random::{OsEntropy, draw};
use serde_json::{Value, json};
use store::{Observation, Store};

/// The directory of held end observations, in the home.
const DIR: &str = "held-ends";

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
/// file once held; one the store cannot take yet stays. A file that does
/// not read is removed, counted and audited through `audit` (I6). Two
/// openers that take one at once hold it twice, and neither copy orders
/// anything.
pub(super) fn take(home: &Home, store: &mut Store, audit: &dyn Fn(&Occurrence)) {
    let Ok(listing) = fs::read_dir(home.root().join(DIR)) else {
        return;
    };
    for entry in listing.flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path: PathBuf = entry.path();
        match read(&path) {
            Some(end) => {
                if store.hold_unordered(&end).is_ok() {
                    let _ = fs::remove_file(&path);
                }
            }
            None => {
                if fs::remove_file(&path).is_ok() {
                    audit(&Occurrence::Degraded {
                        kind: Kind::Failed,
                        counter: Counter::HookFailed,
                        operation: "hook SessionEnd",
                        detail: "a held end observation does not read",
                    });
                }
            }
        }
    }
}

/// The end observation the file at `path` holds, if it reads.
fn read(path: &Path) -> Option<Observation> {
    let held: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;

    Some(Observation {
        hook: hook::Hook::SessionEnd.name().to_owned(),
        harness_session: held["harness_session"].as_str()?.to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: held["offset"].as_u64(),
        source: None,
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at: held["at"].as_u64()?,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    })
}
