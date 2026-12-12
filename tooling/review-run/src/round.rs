//! What a later round of a review reads and writes on disk (ENG-47): the
//! previous review's [`Round`] record, read and decided on beside the
//! pull request's diff, the specialists' diffs and contexts narrowed to
//! an interdiff round's files, and put back for the full round that
//! follows it. [`crate::interdiff`] holds the decisions; this holds the
//! files. A record or a diff that does not read is named, counted and
//! makes a full round, never taken for an empty one (I6).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use review_bundle::cli::CONTEXTS;
use review_bundle::diff::sections;

use crate::carry::{self, Carrying};
use crate::findings::Tracked;
use crate::interdiff::{
    Interdiff, Mode, Narrowed, Round, Why, decide, digests, narrow, recheck_note,
    rechecked_findings,
};
use crate::plan::Plan;
use crate::reading::diff_file;
use crate::{REVIEW, run_id};

/// Where, under the work directory, the pull request's diff against
/// main is, as git wrote it.
pub const DIFF: &str = "pr.diff";
/// The most bytes a round record may hold.
pub const MAX_BYTES: usize = 1 << 20;

/// What a review says when an interdiff round would dispatch no file.
const NOTHING_DISPATCHED: &str = "an interdiff round would dispatch no file, so nothing would be read again: this review is a full round";

/// The previous review's round, as the command line names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prior {
    /// The record's file.
    pub file: String,
    /// Whether its head is an ancestor of this review's head or equal
    /// to it, as git says.
    pub ancestor: bool,
    /// The file of the generalists' answers the same review kept, when
    /// it kept one.
    pub carry: Option<String>,
}

/// What a review's round is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub mode: Mode,
    /// Whether a record or the diff did not read: counted.
    pub unreadable: bool,
    /// The digest of each file's diff, when the diff read.
    pub now: Option<BTreeMap<String, String>>,
}

/// The round the review in `workdir` is: from the previous review's
/// record `prior` names, its findings `findings` and the diff. Whatever
/// does not read is told to `progress` and makes a full round.
pub fn choose(
    workdir: &Path,
    prior: Option<&Prior>,
    findings: Option<&[Tracked]>,
    progress: &(dyn Fn(&str) + Sync),
) -> Chosen {
    let path = workdir.join(DIFF);
    let now = match fs::read(&path) {
        Ok(bytes) => digests(&String::from_utf8_lossy(&bytes)),
        Err(e) => {
            progress(&format!(
                "read {}: {e}; the round of this review is not kept, and it is a full round",
                path.display()
            ));
            return full(Why::Unreadable, true, None);
        }
    };
    let Some(prior) = prior else {
        return full(Why::NoPrevious, false, Some(now));
    };
    match read(&prior.file) {
        Err(e) => {
            progress(&format!(
                "the previous review's round record does not read, so this review is a full round: {e}"
            ));
            full(Why::Unreadable, true, Some(now))
        }
        Ok(round) => match findings {
            None => {
                progress(
                    "a round record came with no previous findings, so this review is a full round",
                );
                full(Why::Unreadable, true, Some(now))
            }
            Some(findings) => {
                let mode = decide(Some(&round), findings, prior.ancestor, &now);
                if mode == Mode::Full(Why::NothingDispatched) {
                    progress(NOTHING_DISPATCHED);
                }
                Chosen {
                    mode,
                    unreadable: false,
                    now: Some(now),
                }
            }
        },
    }
}

/// A full round for `why`.
fn full(why: Why, unreadable: bool, now: Option<BTreeMap<String, String>>) -> Chosen {
    Chosen {
        mode: Mode::Full(why),
        unreadable,
        now,
    }
}

/// The round record in the file `path`.
///
/// # Errors
///
/// Fails, naming why, when the file does not read, is past
/// [`MAX_BYTES`], is no round or names a head that is no commit.
pub fn read(path: &str) -> Result<Round, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    if text.len() > MAX_BYTES {
        return Err(format!(
            "{path} is {} bytes, past the {MAX_BYTES} a review reads",
            text.len()
        ));
    }
    let round = Round::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    if !run_id::is_commit(&round.head) {
        return Err(format!("{path}: head {:?} is no commit id", round.head));
    }

    Ok(round)
}

/// What a review's round comes to once its files are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rounded {
    pub mode: Mode,
    /// The digest of each file's diff, when the diff read.
    pub now: Option<BTreeMap<String, String>>,
    /// Whether a round record or the diff did not read: counted.
    pub unreadable: bool,
    /// What an interdiff round wrote over, to put back for a full one.
    pub restore: Vec<(PathBuf, String)>,
    /// What the round does with each generalist's answer on the previous
    /// head (ENG-47); the full dispatch alone for a full round.
    pub carrying: Carrying,
}

/// The round of the review in `workdir`, `plan` narrowed to it when it is
/// an interdiff round. `after`, when given, says the round follows an
/// interdiff round of this run, with whether a record did not read in
/// it: a full round, read of nothing.
///
/// # Errors
///
/// Fails when an interdiff round's files cannot be written.
pub fn of(
    workdir: &Path,
    prior: Option<&Prior>,
    plan: &mut Plan,
    previous: Option<&[Tracked]>,
    after: Option<bool>,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Rounded, String> {
    let chosen = match after {
        Some(unreadable) => Chosen {
            mode: Mode::Full(Why::AfterInterdiff),
            unreadable,
            now: choose(workdir, None, None, progress).now,
        },
        None => choose(workdir, prior, previous, progress),
    };
    let mut restore = Vec::new();
    let mut mode = chosen.mode;
    let mut nothing = false;
    let mut carrying = Carrying {
        full: plan.dispatch.clone(),
        ..Carrying::default()
    };
    if let Mode::Interdiff(interdiff) = &mut mode {
        let open = previous.unwrap_or_default();
        let applied = apply(workdir, plan, interdiff, open, progress)?;
        // A round no specialist is left to run, with no open finding to
        // carry, rechecks nothing: it is a full round.
        nothing = applied.plan.dispatch.is_empty() && applied.orphaned.is_empty();
        // No specialist can check them: carried, and named in the summary.
        for path in &applied.orphaned {
            interdiff.dispatch.remove(path);
            interdiff.carried.insert(path.clone());
        }
        if nothing {
            put_back(&applied.restore)?;
        } else {
            *plan = applied.plan;
            restore = applied.restore;
            carrying = carried(
                workdir,
                prior,
                plan,
                (&carrying.full, interdiff),
                open,
                progress,
            )?;
        }
    }
    if !matches!(mode, Mode::Interdiff(_)) || nothing {
        // A full round hands no generalist an answer of an earlier head.
        carry::clear(workdir)?;
    }
    if nothing {
        progress(NOTHING_DISPATCHED);
        mode = Mode::Full(Why::NothingDispatched);
    }

    Ok(Rounded {
        mode,
        now: chosen.now,
        unreadable: chosen.unreadable,
        restore,
        carrying,
    })
}

/// What the interdiff round `interdiff` does with each generalist of
/// `full`, `plan` the round's narrowed plan, from the answers the
/// previous review kept, if `prior` names a file of them: each
/// generalist carried or run again with its answer, one with none usable
/// named and counted; `plan` gets back each generalist that is to run.
fn carried(
    workdir: &Path,
    prior: Option<&Prior>,
    plan: &mut Plan,
    (full, interdiff): (&crate::plan::Dispatch, &Interdiff),
    open: &[Tracked],
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Carrying, String> {
    let kept = match prior.and_then(|p| p.carry.as_ref().map(|c| (p, c))) {
        Some((prior, file)) => read(&prior.file)
            .and_then(|round| carry::read(file, &round.head))
            .map_err(|e| {
                progress(&format!(
                    "the previous review's generalists' answers do not read, so every generalist runs normally: {e}"
                ));
                "the previous review's answers do not read".to_owned()
            }),
        None => Err("the previous review kept no answers of its generalists".to_owned()),
    };
    let carrying = carry::decide(
        kept.as_ref().map_err(String::as_str),
        full,
        &plan.dispatch,
        interdiff,
        open,
    );
    carry::restore(plan, &carrying);
    carry::hand(workdir, &carrying, interdiff)?;
    carry::lines(&carrying).iter().for_each(|l| progress(l));

    Ok(carrying)
}

/// What an interdiff round changed on disk, to put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The plan the round runs.
    pub plan: Plan,
    /// Each file the round wrote, with the text it had before.
    pub restore: Vec<(PathBuf, String)>,
    /// The files the pull request no longer changes that have open
    /// findings and that no specialist of the round is left to check.
    pub orphaned: BTreeSet<String>,
}

/// Narrows the review in `workdir` to `interdiff`: each specialist's diff
/// to the dispatched files, its context given the previous review's open
/// findings `previous` on those files to check again. A dispatched file
/// no specialist's diff holds is one the pull request no longer changes:
/// its open findings go to every specialist left, or, with none left, are
/// returned as `orphaned` for the round to carry.
///
/// # Errors
///
/// Fails when a file cannot be written.
pub fn apply(
    workdir: &Path,
    plan: &Plan,
    interdiff: &Interdiff,
    previous: &[Tracked],
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Applied, String> {
    let mut diffs = BTreeMap::new();
    for name in plan.specialists() {
        let path = workdir.join(diff_file(&name));
        match fs::read_to_string(&path) {
            Ok(text) => {
                diffs.insert(name, text);
            }
            // A diff that is missing stays, and its specialist's run says so.
            Err(e) => progress(&format!("read {}: {e}", path.display())),
        }
    }
    let Narrowed { plan, diffs: kept } = narrow(plan, &diffs, interdiff);
    let open = rechecked_findings(previous, interdiff);
    let present: BTreeSet<String> = diffs
        .values()
        .flat_map(|text| sections(text).into_iter().map(|(p, _)| p))
        .collect();
    let (dropped, open): (Vec<&Tracked>, Vec<&Tracked>) = open
        .into_iter()
        .partition(|t| !present.contains(&t.fid.path));
    let orphaned = if kept.is_empty() {
        dropped.iter().map(|t| t.fid.path.clone()).collect()
    } else {
        BTreeSet::new()
    };
    let mut restore = Vec::new();
    let mut orphaned = orphaned;
    let written = write_narrowed(
        workdir,
        &kept,
        &open,
        &dropped,
        &mut restore,
        &mut orphaned,
        progress,
    );
    if let Err(e) = written {
        return Err(undo(&restore, e));
    }

    Ok(Applied {
        plan,
        restore,
        orphaned,
    })
}

/// `error`, once every file in `restore` is put back, so no narrowed file
/// stays for a later full round to read; says so too when one cannot be.
fn undo(restore: &[(PathBuf, String)], error: String) -> String {
    match put_back(restore) {
        Ok(()) => error,
        Err(back) => format!("{error}; and the files could not be put back: {back}"),
    }
}

/// Writes each kept diff and gives its specialist's context the open
/// findings to check. A specialist with findings and no context to tell
/// them in is named to `progress`, and its findings go to `orphaned` to be
/// carried, so none goes unchecked and unnamed (I6).
fn write_narrowed(
    workdir: &Path,
    kept: &BTreeMap<String, String>,
    open: &[&Tracked],
    dropped: &[&Tracked],
    restore: &mut Vec<(PathBuf, String)>,
    orphaned: &mut BTreeSet<String>,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<(), String> {
    for (name, text) in kept {
        replace(&workdir.join(diff_file(name)), text, restore)?;
        let files: Vec<String> = sections(text).into_iter().map(|(p, _)| p).collect();
        let own: Vec<&Tracked> = open
            .iter()
            .copied()
            .filter(|t| files.contains(&t.fid.path))
            .chain(dropped.iter().copied())
            .collect();
        if own.is_empty() {
            continue;
        }
        let context = workdir.join(format!("{REVIEW}/{CONTEXTS}/{name}.md"));
        if context.is_file() {
            append(&context, &recheck_note(&own), restore)?;
        } else {
            progress(&format!(
                "{} is missing, so {name} is not told the open findings to check again: carried",
                context.display()
            ));
            orphaned.extend(own.iter().map(|t| t.fid.path.clone()));
        }
    }

    Ok(())
}

/// Writes `text` over the file at `path`, keeping what it held.
fn replace(path: &Path, text: &str, restore: &mut Vec<(PathBuf, String)>) -> Result<(), String> {
    let old = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    restore.push((path.to_path_buf(), old));

    Ok(())
}

/// Adds `note` to the end of the file at `path`, keeping what it held.
fn append(path: &Path, note: &str, restore: &mut Vec<(PathBuf, String)>) -> Result<(), String> {
    let old = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    replace(path, &format!("{old}{note}"), restore)
}

/// Puts back every file `restore` holds, so a full round reads what the
/// review bundle wrote.
///
/// # Errors
///
/// Fails when a file cannot be written.
pub fn put_back(restore: &[(PathBuf, String)]) -> Result<(), String> {
    for (path, text) in restore.iter().rev() {
        fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
