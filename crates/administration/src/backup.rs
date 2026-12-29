//! Where a backup is written (ADM-06): a new directory of the
//! principal's, outside the home, that only its owner can read. And the
//! backup event that records it once it is written (PRV-01).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::Address;
use serde_json::json;
use store::{NewEvent, Store};

use crate::AdminError;
use crate::home::Home;
use crate::node::Node;

/// Why a backup's directory cannot be made.
#[derive(Debug)]
pub enum DestinationError {
    /// Something is at the path already: a backup is written only into
    /// a directory it made.
    Taken(PathBuf),
    /// The path lies inside the home, where a backup would copy itself
    /// and a purge would leave its content.
    InsideHome(PathBuf),
    /// The directory cannot be made.
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for DestinationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Taken(p) => write!(f, "{} exists already: name a new directory", p.display()),
            Self::InsideHome(p) => write!(f, "{} lies inside the home", p.display()),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for DestinationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Taken(_) | Self::InsideHome(_) => None,
        }
    }
}

/// Makes the directory `dest` for a backup of `home`, readable only by
/// its owner, its parent existing already; returns its whole path. It
/// makes nothing before it knows that path to lie outside the home.
///
/// # Errors
///
/// Fails when something is there, when it lies inside the home, or when
/// it cannot be made.
pub fn destination(home: &Home, dest: &Path) -> Result<PathBuf, DestinationError> {
    let io = |source| DestinationError::Io {
        path: dest.to_path_buf(),
        source,
    };
    let taken = || DestinationError::Taken(dest.to_path_buf());
    // A path that ends in no name, such as `..`, names no new directory.
    let name = dest.file_name().ok_or_else(taken)?;
    let parent = dest.parent().filter(|p| !p.as_os_str().is_empty());
    let parent = fs::canonicalize(parent.unwrap_or(Path::new("."))).map_err(io)?;
    let whole = parent.join(name);
    if whole.starts_with(fs::canonicalize(home.root()).map_err(io)?) {
        return Err(DestinationError::InsideHome(dest.to_path_buf()));
    }
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only Unix sets a mode"))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&whole).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => taken(),
        _ => io(e),
    })?;

    Ok(whole)
}

/// Records in `node`'s device seat, in its personal room, that `copy` was
/// written of `store`: a structural event that says how many writers and
/// events the copy holds and never where it is, which the audit log alone
/// does (PRV-01, SEC-31). It is no principal act. The copy lacks this
/// event, which follows all it holds. The counts are read from the copy's
/// writers and their heads, as each log holds every seq up to its head, so
/// `parinn verify` of the copy still has to bear them out.
///
/// # Errors
///
/// Fails, recording nothing, when the copy cannot be read, no commitment
/// key can be drawn or the store fails.
pub fn record(
    store: &mut Store,
    node: &Node,
    copy: &Store,
    entropy: &mut dyn Entropy,
) -> Result<Address, AdminError> {
    let writers = copy.writers()?;
    let mut events = 0;
    for writer in &writers {
        events += copy.head(*writer)?.map_or(0, |head| head.get());
    }
    let event = NewEvent {
        kind: EventKind::Backup,
        provenance: Provenance::Structural,
        content: json!({"writers": writers.len(), "events": events}),
        commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
        transcript_timestamp: None,
    };

    store
        .append(node.device_writer(), &[event])?
        .pop()
        .ok_or(AdminError::Node("the store recorded no backup event"))
}

#[cfg(test)]
mod tests;
