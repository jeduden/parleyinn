use std::mem::MaybeUninit;

use key::random::{Entropy, OsEntropy};

use super::*;

/// A random source that counts on from a start: each fill writes the next
/// count into every byte, so what a start mints from it is the same in
/// each test run.
pub(crate) struct CountingFrom(pub(crate) u8);

impl Entropy for CountingFrom {
    fn fill<'b>(&mut self, out: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        self.0 = self.0.wrapping_add(1);

        Ok(out.write_copy_of_slice(&vec![self.0; out.len()]))
    }
}

/// A random source that fails after this many draws.
pub(crate) struct Draws(pub(crate) u32);

impl Entropy for Draws {
    fn fill<'b>(&mut self, out: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        self.0 = self
            .0
            .checked_sub(1)
            .ok_or_else(|| key::KeyError::Malformed("entropy".into()))?;
        OsEntropy.fill(out)
    }
}

/// Where [`CountingFrom`] starts for a node's genesis start and for each
/// node identity change after it, so that the writer id of each device
/// seat is before that of the one it replaced.
pub(crate) const STARTS: [u8; 4] = [3, 12, 35, 49];

#[test]
fn errors_explain_themselves_and_keep_their_cause() {
    let io = AdminError::Io {
        path: PathBuf::from("/h"),
        source: std::io::Error::other("x"),
    };
    assert_eq!(io.to_string(), "/h: x");
    assert!(std::error::Error::source(&io).is_some());
    let key = AdminError::from(key::KeyError::Malformed("k".into()));
    assert_eq!(key.to_string(), "malformed k");
    assert!(std::error::Error::source(&key).is_some());
    let store = AdminError::from(store::StoreError::Newer { found: 9 });
    assert!(store.to_string().contains("version 9"));
    assert!(std::error::Error::source(&store).is_some());
    assert!(std::error::Error::source(&AdminError::NoHome).is_none());
    assert!(std::error::Error::source(&AdminError::Node("n")).is_none());
    let repository = AdminError::Repository("r");
    assert_eq!(repository.to_string(), "r");
    assert!(std::error::Error::source(&repository).is_none());
    let read = AdminError::RepositoryRead(::repository::Error::Deadline);
    assert!(
        read.to_string()
            .starts_with("the repository's git data cannot be read: ")
    );
    assert!(std::error::Error::source(&read).is_some());
    let unresolved = AdminError::Unresolved {
        what: "worktree",
        source: std::io::Error::other("gone"),
    };
    assert_eq!(
        unresolved.to_string(),
        "the worktree cannot be resolved: gone"
    );
    assert!(std::error::Error::source(&unresolved).is_some());
}

#[test]
fn the_home_s_refusals_name_what_they_refuse_and_have_no_cause() {
    let p = || PathBuf::from("/h");
    for e in [
        AdminError::LoosePermissions {
            path: p(),
            mode: 0o755,
        },
        AdminError::OtherOsUser {
            path: p(),
            uid: 1,
            running: 2,
        },
        AdminError::SymbolicLink { path: p() },
        AdminError::HomeIdBinding { path: p() },
        AdminError::HomeIdMismatch,
        AdminError::HomeIdMissing,
    ] {
        assert!(std::error::Error::source(&e).is_none(), "{e}");
    }
    let os = AdminError::OsUser(std::io::Error::other("no pipe"));
    assert_eq!(os.to_string(), "learn the running OS user: no pipe");
    assert!(std::error::Error::source(&os).is_some());
}
