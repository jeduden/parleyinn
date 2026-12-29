//! The report of a measurement in which a program was killed while it
//! wrote its profile. An instrumented program writes its profile as it
//! exits, so a crash test's `SIGKILL` (ENG-06) can cut the file short.
//! llvm-profdata cannot read such a partial profile, and by default
//! fails the whole report for it. A kill a moment earlier leaves no
//! profile and fails nothing, so a few partial profiles are left out,
//! counted and named (I6). More than a few, or a profile that fails in
//! any other way, still fail the measurement.

use crate::Host;

/// The most partial profiles one report leaves out. Kills rarely land
/// while a profile is written: more than this points at another cause.
pub const MOST_LEFT_OUT: usize = 3;

/// What llvm-profdata says of a raw profile that ends early.
const CUT_SHORT: &str = "(file header is corrupt)";

/// The lcov the cargo command `args` exports. When that fails, exports
/// it again without the profiles that cannot be read, and warns of each
/// one, provided they are few and all partial.
///
/// # Errors
///
/// Fails with the first command's error unless partial profiles alone
/// explain it, and when there are more than [`MOST_LEFT_OUT`] of them.
pub fn report(host: &dyn Host, args: &[String]) -> Result<String, String> {
    let failed = match host.cargo_output(args) {
        Ok(text) => return Ok(text),
        Err(e) => e,
    };
    let mut lenient = args.to_vec();
    lenient.extend(["--failure-mode", "all"].map(str::to_owned));
    let Ok((text, stderr)) = host.cargo_captured(&lenient) else {
        return Err(failed);
    };
    let Some(partial) = partial_profiles(&stderr) else {
        return Err(failed);
    };
    let named = format!("{} cut short: {}", count(partial.len()), partial.join(", "));
    if partial.len() > MOST_LEFT_OUT {
        return Err(format!(
            "{named}; at most {MOST_LEFT_OUT} may be left out, so look for what stops the \
             programs under test as they exit"
        ));
    }
    host.warn(&format!(
        "left out {named}; a program killed while it exits leaves one, and the lines only it \
         ran count as missed"
    ));

    Ok(text)
}

/// The raw profiles llvm-profdata's `stderr` warns are cut short, or
/// `None` when it names none, or one it could not read for another
/// reason.
fn partial_profiles(stderr: &str) -> Option<Vec<&str>> {
    let mut partial = Vec::new();
    for line in stderr.lines() {
        let Some((path, reason)) = line
            .strip_prefix("warning: ")
            .and_then(|l| l.split_once(".profraw: "))
        else {
            continue;
        };
        if !reason.ends_with(CUT_SHORT) {
            return None;
        }
        partial.push(path.rsplit('/').next().unwrap_or(path));
    }

    Some(partial).filter(|p| !p.is_empty())
}

/// `n` profiles, in words.
fn count(n: usize) -> String {
    match n {
        1 => "1 profile".to_owned(),
        n => format!("{n} profiles"),
    }
}

#[cfg(test)]
mod tests;
