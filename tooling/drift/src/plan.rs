//! What `drift-plan` prints for CI: the shards of the drift job's
//! matrix, from the cases the run injects, and whether it injects
//! every case (ENG-27).

use std::io::Write;
use std::path::Path;

use crate::{cases, select_since, shard_count};

/// Writes to `out` for `$GITHUB_OUTPUT` the line `shards=[0,1,...]` and
/// the line `full=`, `true` when the run injects every case, and to
/// `log` how many cases a run of the checkout at `root` selects since
/// `since`. Returns the exit code: 1 when the selection fails or `out`
/// cannot be written.
pub fn run_plan(root: &Path, since: Option<&str>, out: &mut dyn Write, log: &mut dyn Write) -> u8 {
    let (line, code) = match plan(root, since, out) {
        Ok(line) => (line, 0),
        Err(line) => (line, 1),
    };
    // A log that cannot be written must not hide the exit code.
    let _ = writeln!(log, "drift: {line}");
    code
}

/// Writes the shards to `out`, and whether they inject every case, and
/// returns what to say of them.
fn plan(root: &Path, since: Option<&str>, out: &mut dyn Write) -> Result<String, String> {
    let all = cases();
    let selected = select_since(root, all.clone(), since)
        .map_err(|e| e.to_string().trim_start_matches("drift: ").to_owned())?;
    let shards = shard_count(&selected, &all);
    let indices: Vec<String> = (0..shards).map(|i| i.to_string()).collect();
    let full = selected.len() == all.len();
    writeln!(out, "shards=[{}]\nfull={full}", indices.join(","))
        .map_err(|e| format!("cannot write the shards: {e}"))?;
    Ok(format!(
        "{} of {} cases selected, {shards} shards",
        selected.len(),
        all.len()
    ))
}

#[cfg(test)]
mod tests;
