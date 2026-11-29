//! The attributes that would make git convert a file between the
//! worktree and the index (REC-27). A worktree match trusts the stat
//! data git recorded, which says the file is what git checked out; under
//! a conversion that is not the tree's bytes, so any attribute file that
//! may set one makes the state undecided.

use crate::Error;

/// The attributes that convert content, set, unset or given a value.
const CONVERTING: [&[u8]; 6] = [
    b"text",
    b"eol",
    b"crlf",
    b"filter",
    b"ident",
    b"working-tree-encoding",
];

const CONVERTS: Error = Error::Unsupported("attribute that converts content");

/// Refuses the attribute file whose bytes are `text` when a line of it
/// may convert content: it names a converting attribute, defines a
/// macro, which could stand for one, or quotes its pattern.
///
/// # Errors
///
/// [`Error::Unsupported`] for such a line.
pub(crate) fn check(text: &[u8]) -> Result<(), Error> {
    for line in text.split(|&b| b == b'\n') {
        let line = line.trim_ascii();
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        if line.starts_with(b"[attr]") || line.starts_with(b"\"") {
            return Err(CONVERTS);
        }
        for token in line.split(u8::is_ascii_whitespace).skip(1) {
            let name = token
                .strip_prefix(b"-")
                .or_else(|| token.strip_prefix(b"!"))
                .unwrap_or(token);
            let name = name.split(|&b| b == b'=').next().unwrap_or(name);
            if CONVERTING.contains(&name) {
                return Err(CONVERTS);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
