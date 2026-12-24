//! The permissions of the store's files: each is created readable only by
//! its owner, and refused when others can read it (SEC-02).

use std::path::Path;

use crate::StoreError;

/// Creates the store file, readable only by its owner, before SQLite
/// opens it, so neither it nor the WAL and shared-memory files SQLite
/// makes beside it with its mode are ever readable by others (§8.1).
/// An existing file is left as it is.
pub(crate) fn create_owner_only(path: &Path) -> Result<(), StoreError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop).map_err(StoreError::Io)
}

/// Refuses a store file others can read (SEC-02), leaving it as it is
/// so the principal sees that it was exposed.
pub(crate) fn owner_only(path: &Path) -> Result<(), StoreError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path)
            .map_err(StoreError::Io)?
            .permissions()
            .mode()
            & 0o777;
        if mode & 0o077 != 0 {
            return Err(StoreError::Permissions { mode });
        }
    }
    #[cfg(not(unix))]
    let _ = path;

    Ok(())
}

#[cfg(test)]
mod tests;
