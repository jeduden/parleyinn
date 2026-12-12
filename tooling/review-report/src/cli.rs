//! The `review-report` command line:
//!
//! - `review-report write --workdir DIR` writes the run list and the
//!   run report of the review in `DIR`, as review-run does after every
//!   run, so they can be written again from a kept work directory;
//! - `review-report stability --out FILE DIR DIR...` compares the
//!   reviews in two or more work directories of one pull-request snapshot
//!   and writes their stability to `FILE`, printing its headline,
//!   `key=value` per line, for the workflow's step outputs;
//! - `review-report snapshots FILE [--only NAME] [--override AGENT=MODEL
//!   [--tree DIR]]` reads the stability measurement's snapshots, keeps the one
//!   named when `--only` is given, and prints its job matrices, for the same
//!   ([`crate::snapshots`]). An override, one agent on another model, is
//!   validated against the agents of `--tree` (the current directory
//!   by default) and printed as `override=` and `override_suffix=`, both
//!   empty without one, for the artifacts' names (ENG-32).

use std::fs;
use std::io::Write;
use std::path::Path;

use crate::stability::{self, Stability};

/// It did what was asked.
pub const EXIT_OK: u8 = 0;
/// A file could not be written.
pub const EXIT_FAILURE: u8 = 1;
/// The command line is wrong.
pub const EXIT_USAGE: u8 = 2;

/// How to call it.
pub const USAGE: &str = "usage: review-report write --workdir DIR | \
review-report stability --out FILE DIR DIR... | \
review-report snapshots FILE [--only NAME] [--override AGENT=MODEL [--tree DIR]]";

/// Runs the command on `args` and returns its exit code.
pub fn run(
    args: impl IntoIterator<Item = String>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let args: Vec<String> = args.into_iter().collect();
    let result = match args.split_first() {
        Some((command, rest)) if command == "write" => write(rest, stderr),
        Some((command, rest)) if command == "stability" => stable(rest, stdout, stderr),
        Some((command, [file, flags @ ..])) if command == "snapshots" => {
            snapshots(file, flags, stdout, stderr)
        }
        _ => Err(EXIT_USAGE),
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(code) => {
            if code == EXIT_USAGE {
                let _ = writeln!(stderr, "{USAGE}");
            }
            code
        }
    }
}

/// `write --workdir DIR`.
fn write(args: &[String], stderr: &mut dyn Write) -> Result<(), u8> {
    let [flag, workdir] = args else {
        return Err(EXIT_USAGE);
    };
    if flag != "--workdir" {
        return Err(EXIT_USAGE);
    }
    let problems = crate::write(Path::new(workdir), None);
    for problem in &problems {
        let _ = writeln!(stderr, "review-report: {problem}");
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(EXIT_FAILURE)
    }
}

/// `stability --out FILE DIR DIR...`.
fn stable(args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> Result<(), u8> {
    let [flag, out, dirs @ ..] = args else {
        return Err(EXIT_USAGE);
    };
    if flag != "--out" || dirs.len() < 2 {
        return Err(EXIT_USAGE);
    }
    let mut notes = Vec::new();
    let reviews: Vec<_> = dirs
        .iter()
        .map(|d| stability::read(Path::new(d), &mut notes))
        .collect();
    for note in &notes {
        let _ = writeln!(stderr, "review-report: {note}");
    }
    let measured = stability::compare_expecting(&reviews, crate::snapshots::SAMPLES);
    let written = serde_json::to_string_pretty(&measured)
        .map_err(|e| e.to_string())
        .and_then(|text| fs::write(out, format!("{text}\n")).map_err(|e| e.to_string()));
    if let Err(e) = written {
        let _ = writeln!(stderr, "review-report: {out} not written: {e}");
        return Err(EXIT_FAILURE);
    }
    for why in &measured.unmeasured {
        let _ = writeln!(
            stderr,
            "review-report: {why}; their stability means nothing"
        );
    }
    // The workflow reads the headline from this output: one that does
    // not print fails the step rather than leave it empty (I6).
    if let Err(e) = write!(stdout, "{}", headline(&measured)) {
        let _ = writeln!(stderr, "review-report: print the headline: {e}");
        return Err(EXIT_FAILURE);
    }

    Ok(())
}

/// What `snapshots` was asked beyond its file.
#[derive(Default)]
struct Chosen {
    only: Option<String>,
    over: Option<String>,
    tree: Option<String>,
}

/// Reads the flags of `snapshots`, each given at most once.
fn chosen(flags: &[String]) -> Result<Chosen, u8> {
    let mut chosen = Chosen::default();
    let mut rest = flags.iter();
    while let Some(flag) = rest.next() {
        let slot = match flag.as_str() {
            "--only" => &mut chosen.only,
            "--override" => &mut chosen.over,
            "--tree" => &mut chosen.tree,
            _ => return Err(EXIT_USAGE),
        };
        match (rest.next(), slot.is_none()) {
            (Some(value), true) => *slot = Some(value.clone()),
            _ => return Err(EXIT_USAGE),
        }
    }

    Ok(chosen)
}

/// The snapshots of `file`, the one `--only` names, and the override
/// `--override` names, validated against `--tree`'s agents, as the
/// matrices and the override's lines.
fn measured(file: &str, chosen: &Chosen) -> Result<String, String> {
    let mut snapshots = fs::read_to_string(file)
        .map_err(|e| format!("read {file}: {e}"))
        .and_then(|text| crate::snapshots::parse(&text))?;
    if let Some(name) = &chosen.only {
        snapshots = crate::snapshots::only(snapshots, name)?;
    }
    let (spec, suffix) = match &chosen.over {
        Some(given) => {
            let over = review_eval::override_model::parse(given)?;
            over.file(Path::new(chosen.tree.as_deref().unwrap_or(".")))?;
            (over.spec(), over.suffix())
        }
        None => (String::new(), String::new()),
    };

    Ok(format!(
        "{}override={spec}\noverride_suffix={suffix}\n",
        crate::snapshots::matrices(&snapshots)
    ))
}

/// `snapshots FILE [--only NAME] [--override AGENT=MODEL [--tree DIR]]`.
fn snapshots(
    file: &str,
    flags: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), u8> {
    let chosen = chosen(flags)?;
    if chosen.tree.is_some() && chosen.over.is_none() {
        return Err(EXIT_USAGE);
    }
    match measured(file, &chosen) {
        Ok(lines) => {
            let _ = write!(stdout, "{lines}");
            Ok(())
        }
        Err(e) => {
            let _ = writeln!(stderr, "review-report: {e}");
            Err(EXIT_FAILURE)
        }
    }
}

/// The headline of `s`, `key=value` per line.
#[must_use]
pub fn headline(s: &Stability) -> String {
    format!(
        "reviews={}\nflip_rate={}\njaccard={}\nstable={}\nsame_snapshot={}\nwithin_limits={}\n",
        s.reviews, s.flip_rate, s.jaccard, s.stable, s.same_snapshot, s.within_limits
    )
}

#[cfg(test)]
mod tests;
