//! Timing the `SessionStart` hook handler while it builds a restore
//! block (NFR-02, ENG-15): the home it runs over, prepared once through
//! the core under test, and each sample on a copy of that home.
//!
//! The principal's acts need a terminal, so preparing runs them at a
//! pseudo-terminal, which util-linux `script` gives.

use std::path::Path;
use std::time::Duration;

use super::{
    Attempt, FLUSH_DEADLINE, PREPARE_DEADLINE, output_of, time_program, time_program_answering,
    unexceeded,
};
use crate::fixture;
use crate::suite::{Benchmark, HOOK_LINES};

pub(super) mod joined_rooms;

/// The reason each quarantine is recorded with.
const REASON: &str = "a benchmark's quarantine";

/// A home whose principal added pins, each of which restores by its first
/// version, whether edits of it were quarantined or its room was joined:
/// made once, outside every sample's time, and copied by the samples.
#[derive(Debug)]
pub(super) struct Prepared {
    home: fixture::Home,
}

/// The first version of the pin `n`: the text its restore block holds.
/// At 41 model tokens by the core's estimate, 24 of them fit the
/// default pin budget of 1,000.
fn first_text(n: usize) -> String {
    format!("Benchmark pin {n:02}: never push to main, open a pull request instead.")
}

/// The newest version of the pin `n`, which is quarantined.
fn newest_text(n: usize) -> String {
    format!("Edited benchmark pin {n:02}: ask before a release tag is moved.")
}

/// Has `program` add `pins` pins to a fresh home, edit each once, and
/// record `quarantines` quarantines, at least one. The last covers
/// every edit; the others exclude no version of a pin.
///
/// # Errors
///
/// Fails when the home cannot be made, the core refuses an act, or it
/// does not print an address for each pin.
pub(super) fn prepare(program: &Path, pins: usize, quarantines: usize) -> Result<Prepared, String> {
    let home = fixture::Home::with_transcripts(&std::env::temp_dir(), &[])
        .map_err(|e| format!("make a home: {e}"))?;
    let act = |words: &[&str]| command_line(program, words);

    let adds: Vec<String> = (0..pins)
        .map(|n| act(&["pin", "add", &first_text(n)]))
        .collect();
    let added = addresses(&at_terminal(&home, &adds)?);
    let Some((writer, last)) = added.last().filter(|_| added.len() == pins) else {
        return Err(format!(
            "pin add printed {} addresses for {pins} pins",
            added.len()
        ));
    };

    let edits: Vec<String> = added
        .iter()
        .enumerate()
        .map(|(n, (writer, seq))| {
            act(&["pin", "edit", &format!("{writer}:{seq}"), &newest_text(n)])
        })
        .collect();
    at_terminal(&home, &edits)?;

    // Nothing else writes to this home, so the edits' seqs directly
    // follow the last add's.
    let newest = format!("{writer}:{}-{}", last + 1, last + added.len() as u64);
    let quarantine = |selector: &str, selected: &str| {
        act(&["quarantine", "add", selector, selected, "--reason", REASON])
    };
    let cuts: Vec<String> = (1..quarantines)
        .map(|run| quarantine("--run", &format!("run-{run}")))
        .chain([quarantine("--range", &newest)])
        .collect();
    at_terminal(&home, &cuts)?;

    Ok(Prepared { home })
}

/// The addresses `printed` gives, one for each `pinned at` line: the
/// writer and the seq.
fn addresses(printed: &str) -> Vec<(String, u64)> {
    printed
        .lines()
        .filter_map(|line| {
            let (writer, seq) = line.strip_prefix("pinned at ")?.split_once(':')?;
            Some((writer.to_owned(), seq.parse().ok()?))
        })
        .collect()
}

/// The shell's command line that runs `program` with `words`.
fn command_line(program: &Path, words: &[&str]) -> String {
    let program = quoted(&program.to_string_lossy());
    words
        .iter()
        .fold(program, |line, word| line + " " + &quoted(word))
}

/// `word` quoted for the shell.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// What the command `lines` print, run in order over `home` at a
/// pseudo-terminal until one fails: the core takes a principal's act
/// only where its stdin and stdout are both a terminal. The lines go
/// through a file, so a failure's report stays short.
///
/// The options are util-linux `script`'s. macOS has a `script` that
/// takes others, so there this fails.
#[cfg(unix)]
fn at_terminal(home: &fixture::Home, lines: &[String]) -> Result<String, String> {
    let file = home
        .write("acts.sh", &format!("set -e\n{}\n", lines.join("\n")))
        .map_err(|e| format!("write the acts: {e}"))?;
    let run = format!("exec /bin/sh {}", quoted(&file.to_string_lossy()));
    let args = ["-qefc", &run, "/dev/null"];
    output_of(Path::new("script"), &args, &home.env(), PREPARE_DEADLINE)
        .map(|printed| printed.replace('\r', ""))
}

/// Off Unix there is no `script` to give a pseudo-terminal.
#[cfg(not(unix))]
fn at_terminal(_: &fixture::Home, _: &[String]) -> Result<String, String> {
    Err("a restore block's benchmark pins at a Unix pseudo-terminal".to_owned())
}

/// Fails unless the hook's `answer` holds the first version of each of
/// `pins` pins and no newest one: the sample then timed no restore
/// block, or one short of a pin.
fn built(answer: &str, pins: usize) -> Result<(), String> {
    let held = |text: fn(usize) -> String| (0..pins).filter(|n| answer.contains(&text(*n))).count();
    let (first, quarantined) = (held(first_text), held(newest_text));
    if first == pins && quarantined == 0 {
        return Ok(());
    }

    Err(format!(
        "the hook answer holds the first version of {first} of {pins} pins and a quarantined \
         version of {quarantined}: no restore block holding every pin was timed"
    ))
}

/// One sample of the `SessionStart` hook handler over a fresh home that
/// holds a copy of `prepared`'s ParleyInn home with its `pins` pins.
/// Failed as [`Attempt::Overran`] when its handler counted an overrun,
/// whatever it answered.
pub(super) fn sample(
    program: &Path,
    benchmark: &Benchmark,
    prepared: &Prepared,
    pins: usize,
    deadline: Duration,
) -> Result<Duration, Attempt> {
    let name = benchmark.name;
    let failed = |e: String| Attempt::Failed(format!("{name}: {e}"));
    let home =
        fixture::Home::with_transcript(&std::env::temp_dir(), &fixture::transcript(HOOK_LINES))
            .and_then(|home| home.copy_parinn_home(&prepared.home).map(|()| home))
            .map_err(|e| failed(format!("make the fixture: {e}")))?;
    // As for any hook sample: the handler's commit waits on no earlier write.
    let _ = time_program(Path::new("sync"), &[], FLUSH_DEADLINE);
    let input = home.hook_input("SessionStart").into_bytes();
    let (took, answer) =
        time_program_answering(program, benchmark.args, &home.env(), input, deadline)
            .map_err(Attempt::Failed)?;
    unexceeded(&home, name)?;
    built(&answer, pins).map_err(failed).map(|()| took)
}

#[cfg(unix)]
#[cfg(test)]
mod tests;
