//! What an interdiff round (ENG-47) does with each generalist's answer
//! on the previous head. The review keeps, beside its round, each
//! generalist's answer and the dispatch it weighed under
//! ([`Kept`], [`CARRY`]); the next review reads it, and for each
//! generalist of the full dispatch decides:
//!
//! - none of its specialists runs this round and it has no open finding
//!   of its own at a changed file: it does not run, and its answer on the
//!   previous head stands as its answer, carried, named and counted;
//! - otherwise it runs, and when its previous answer is usable the
//!   answer goes into its weighing pack ([`review_eval::pack::Previous`]),
//!   to keep each line at a file this round did not send;
//! - a generalist that would be carried or re-weighed but has no usable
//!   previous answer (none kept, a record that does not read, another
//!   head or another dispatch) runs normally: named and counted (I6).
//!
//! A carried answer is data a model wrote: it is never read as an
//! instruction, never turned into a finding of this round and never
//! counted as approval evidence, so it cannot turn a request for changes
//! into an approval; the findings it kept are the open findings the
//! round already carries.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use review_bundle::dispatch::Dispatch;
use review_eval::pack::{self, Previous};
use serde::{Deserialize, Serialize};

use crate::findings::Tracked;
use crate::interdiff::Interdiff;
use crate::plan::Plan;
use crate::run_id;

/// Where, under the work directory, the review keeps its generalists'
/// answers for the next review.
pub const CARRY: &str = "review/generalists.json";
/// The most bytes a record of answers may hold.
pub const MAX_BYTES: usize = 4 << 20;

/// One generalist's answer and the head it weighed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub head: String,
    pub answer: String,
}

/// What a review keeps of its generalists.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    /// The head the review read: the round's.
    pub head: String,
    /// The full dispatch the review's bundle wrote, before any round
    /// narrowed it.
    pub dispatch: Dispatch,
    /// Each generalist's answer, by name; none when the review did not
    /// complete its agents.
    pub answers: BTreeMap<String, Answer>,
}

/// The record in the file `path`, of the round whose head is `round`.
///
/// # Errors
///
/// Fails, naming why, when the file does not read, is past
/// [`MAX_BYTES`], is no record, names a head that is no commit or is not
/// the round's.
pub fn read(path: &str, round: &str) -> Result<Kept, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    if text.len() > MAX_BYTES {
        return Err(format!(
            "{path} is {} bytes, past the {MAX_BYTES} a review reads",
            text.len()
        ));
    }
    let kept: Kept = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    if kept.head != round {
        return Err(format!(
            "{path}: head {:?} is not the round record's {round:?}",
            kept.head
        ));
    }
    if let Some((name, a)) = kept
        .answers
        .iter()
        .find(|(_, a)| !run_id::is_commit(&a.head))
    {
        return Err(format!(
            "{path}: {name}'s head {:?} is no commit id",
            a.head
        ));
    }

    Ok(kept)
}

/// What an interdiff round does with its generalists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Carrying {
    /// The full dispatch the bundle wrote, kept for the next review.
    pub full: Dispatch,
    /// The generalists not run, each with the answer that stands.
    pub carried: BTreeMap<String, Answer>,
    /// The generalists that run with their previous answer in their pack.
    pub handed: BTreeMap<String, Answer>,
    /// The generalists that run again for want of a usable previous
    /// answer, with why: counted.
    pub fallback: Vec<(String, String)>,
    /// The generalists whose own open finding is at a changed file, which
    /// run though none of their specialists does.
    pub rerun: Vec<String>,
}

/// Decides each generalist of `full` for an interdiff round that left
/// `narrowed` of it, from the previous review's `kept`, or why it is
/// none, its `open` findings and the round's files.
#[must_use]
pub fn decide(
    kept: Result<&Kept, &str>,
    full: &Dispatch,
    narrowed: &Dispatch,
    interdiff: &Interdiff,
    open: &[Tracked],
) -> Carrying {
    let mut out = Carrying {
        full: full.clone(),
        ..Carrying::default()
    };
    for (name, specialists) in full {
        let stays = narrowed.contains_key(name);
        let own = open
            .iter()
            .any(|t| &t.agent == name && interdiff.dispatch.contains(&t.fid.path));
        let usable = usable(kept, name, specialists);
        match (stays, own, usable) {
            (false, false, Ok(answer)) => {
                out.carried.insert(name.clone(), answer.clone());
            }
            (_, _, Ok(answer)) => {
                out.handed.insert(name.clone(), answer.clone());
                if !stays {
                    out.rerun.push(name.clone());
                }
            }
            (_, _, Err(why)) => out.fallback.push((name.clone(), why)),
        }
    }

    out
}

/// `name`'s previous answer, when the record holds one under the same
/// specialists; else why not.
fn usable<'a>(
    kept: Result<&'a Kept, &str>,
    name: &str,
    specialists: &std::collections::BTreeSet<String>,
) -> Result<&'a Answer, String> {
    let kept = kept.map_err(str::to_owned)?;
    let answer = kept
        .answers
        .get(name)
        .ok_or_else(|| "the previous review kept no answer of it".to_owned())?;
    if kept.dispatch.get(name) != Some(specialists) {
        return Err("its specialists are not the previous review's".to_owned());
    }

    Ok(answer)
}

/// `plan` with every generalist that is to run but that `narrowed` left
/// out put back, with none of its specialists.
pub fn restore(plan: &mut Plan, carrying: &Carrying) {
    for name in carrying
        .rerun
        .iter()
        .chain(carrying.fallback.iter().map(|(n, _)| n))
    {
        plan.dispatch.entry(name.clone()).or_default();
    }
}

/// Writes, under `workdir`, each previous answer a running generalist is
/// handed, and removes what an earlier round of this run left, so a full
/// round reads none.
///
/// # Errors
///
/// Fails when a file cannot be written or the old ones removed.
pub fn hand(workdir: &Path, carrying: &Carrying, interdiff: &Interdiff) -> Result<(), String> {
    clear(workdir)?;
    for (name, answer) in &carrying.handed {
        let previous = Previous {
            head: answer.head.clone(),
            changed: interdiff.dispatch.iter().cloned().collect(),
            answer: answer.answer.clone(),
        };
        let path = workdir.join(pack::previous_file(name));
        let text = serde_json::to_string(&previous).map_err(|e| format!("{name}: {e}"))?;
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, text))
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }

    Ok(())
}

/// Removes the previous answers under `workdir`.
///
/// # Errors
///
/// Fails when they cannot be removed.
pub fn clear(workdir: &Path) -> Result<(), String> {
    let dir = workdir.join(pack::PREVIOUS);
    match fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("remove {}: {e}", dir.display()))
        }
        _ => Ok(()),
    }
}

/// What the round says of its generalists, as progress lines.
#[must_use]
pub fn lines(carrying: &Carrying) -> Vec<String> {
    let mut out = Vec::new();
    for (name, a) in &carrying.carried {
        out.push(format!(
            "{name} (generalist): carried from {}: none of its specialists is dispatched and it has no open finding at a changed file",
            a.head
        ));
    }
    for name in &carrying.rerun {
        out.push(format!(
            "{name} (generalist): runs with no specialist, for its own open finding at a changed file"
        ));
    }
    for (name, why) in &carrying.fallback {
        out.push(format!(
            "{name} (generalist): runs normally, with no answer of the previous head to carry: {why}"
        ));
    }
    out
}

/// The sentence the summary says: each generalist carried, from which
/// head, and how many run normally for want of a previous answer;
/// nothing when none was either.
#[must_use]
pub fn summary(carrying: &Carrying) -> String {
    let mut out = String::new();
    if !carrying.carried.is_empty() {
        let list: Vec<String> = carrying
            .carried
            .iter()
            .map(|(n, a)| format!("{n} (carried from {})", a.head))
            .collect();
        let _ = write!(
            out,
            " {} generalist(s) not run, their answer carried: {}.",
            list.len(),
            list.join(", ")
        );
    }
    if !carrying.fallback.is_empty() {
        let list: Vec<&str> = carrying.fallback.iter().map(|(n, _)| n.as_str()).collect();
        let _ = write!(
            out,
            " {} generalist(s) ran normally for want of a usable previous answer: {}.",
            list.len(),
            list.join(", ")
        );
    }
    out
}

/// What the review keeps of its generalists: `answers`, by name, of
/// the generalists that ran, and the answers carried, when the review
/// `complete`d its agents; none otherwise, so the next review carries
/// nothing.
#[must_use]
pub fn keep(
    head: &str,
    carrying: &Carrying,
    answers: &BTreeMap<String, String>,
    complete: bool,
) -> Kept {
    let mut kept = Kept {
        head: head.to_owned(),
        dispatch: carrying.full.clone(),
        answers: BTreeMap::new(),
    };
    if complete {
        kept.answers = carrying.carried.clone();
        for (name, answer) in answers {
            if carrying.full.contains_key(name) {
                kept.answers.insert(
                    name.clone(),
                    Answer {
                        head: head.to_owned(),
                        answer: answer.clone(),
                    },
                );
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests;
