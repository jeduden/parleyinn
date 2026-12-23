//! The descriptors the watch program itself was handed, which the check
//! would inherit and read from without opening anything.

use std::fs;
use std::io;
use std::path::Path;

const CLOSE_ON_EXEC: u32 = 0o2_000_000;

/// The descriptors above standard error that a started program keeps,
/// of the process whose `/proc` folder `process` is.
pub fn inherited(process: &Path) -> io::Result<Vec<u32>> {
    let mut kept = Vec::new();
    for entry in fs::read_dir(process.join("fd"))? {
        let name = entry?.file_name();
        let Some(number) = name.to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let info = fs::read_to_string(process.join("fdinfo").join(&name))?;
        let flags = info
            .lines()
            .find_map(|l| l.strip_prefix("flags:"))
            .and_then(|f| u32::from_str_radix(f.trim(), 8).ok());
        // One whose flags cannot be read counts as kept.
        if number > 2 && flags.is_none_or(|f| f & CLOSE_ON_EXEC == 0) {
            kept.push(number);
        }
    }
    kept.sort_unstable();
    Ok(kept)
}

#[cfg(test)]
mod tests;
