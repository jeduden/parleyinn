//! A review's verdict kept for a comment (ENG-37): a stakeholder's
//! comment brings a review, since consent is a comment, and that review
//! runs no agent when an earlier review of the same head already took
//! every dispatched agent's answer. `review-run previous verdict` weighs
//! what the earlier review kept, its run id, gaps, dispatch, review
//! outcome as raised and consulted agents, against the head and the
//! dispatch of the review the comment brought: it is reused only when
//! the head is the same commit, the dispatch names the same agents, the
//! earlier review left no gap, its review outcome and consulted agents
//! read and it is no interdiff round the rulings leave nothing blocking
//! in. Anything else, a file that is missing or does not read included,
//! is named and never reused, so the agents run (I6). The deterministic
//! findings are never reused: the review bundle states them again, the
//! comment among its inputs. Nor is what a ruling settled: the review
//! outcome kept is the one no ruling had settled yet, and `review-run
//! previous settle` settles it by the rulings as they stand now.

use std::fs;
use std::path::Path;

use crate::rulings::{RAISED, Raised, Rulings, open_blocking};
use crate::{CONSULTED, REVIEW, gaps, run_id};

/// The earlier review's dispatch, under its review directory.
const DISPATCH: &str = "review/dispatch.json";

/// Whether the earlier review's verdict stands for this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It does: no agent runs.
    Reused,
    /// It does not, and why: the agents run.
    Fresh(String),
}

impl Verdict {
    /// The lines the job's outputs take.
    #[must_use]
    pub fn lines(&self) -> String {
        match self {
            Self::Reused => "reused=true\n".to_owned(),
            Self::Fresh(why) => format!("reused=false\nwhy={why}\n"),
        }
    }
}

/// What the earlier review kept, each file's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub run_id: String,
    pub gaps: String,
    pub dispatch: String,
    /// The outcome before any ruling settled a finding of it.
    pub raised: String,
    pub consulted: String,
}

/// The file `rel`, a path under the work directory's `review/`, under
/// the earlier review's directory `dir`.
fn kept_file(dir: &Path, rel: &str) -> Result<String, String> {
    let name = rel
        .strip_prefix(REVIEW)
        .map_or(rel, |r| r.trim_start_matches('/'));
    fs::read_to_string(dir.join(name))
        .map_err(|e| format!("the earlier review kept no {name}: {e}"))
}

/// Reads what the earlier review kept in `dir`.
///
/// # Errors
///
/// Fails naming the first file that is not there or does not read.
pub fn read(dir: &Path) -> Result<Kept, String> {
    Ok(Kept {
        run_id: kept_file(dir, run_id::RUN_ID)?,
        gaps: kept_file(dir, gaps::GAPS)?,
        dispatch: kept_file(dir, DISPATCH)?,
        raised: kept_file(dir, RAISED)?,
        consulted: kept_file(dir, CONSULTED)?,
    })
}

/// Why `kept` does not stand for a review of `head` under `dispatch`,
/// the dispatch file's text, and `rulings`; none when it does.
fn refusal(kept: &Kept, head: &str, dispatch: &str, rulings: &Rulings) -> Result<(), String> {
    let id = run_id::parse(&kept.run_id)?;
    match id.head.as_deref() {
        Some(was) if was == head => {}
        Some(was) => return Err(format!("the earlier review was of {was}, not {head}")),
        None => return Err("the earlier review recorded no head".to_owned()),
    }
    let json = |what: &str, text: &str| {
        serde_json::from_str::<serde_json::Value>(text)
            .map_err(|e| format!("{what} dispatch does not read: {e}"))
    };
    if json("the earlier review's", &kept.dispatch)? != json("this review's", dispatch)? {
        return Err("the dispatch changed since the earlier review".to_owned());
    }
    let gaps = gaps::parse(&kept.gaps)?;
    if !gaps.is_empty() {
        return Err(format!(
            "the earlier review left {} agent run(s) without an accepted report",
            gaps.len()
        ));
    }
    let raised = Raised::parse(&kept.raised).map_err(|e| format!("the earlier review's {e}"))?;
    // An interdiff round approves nothing, so once nothing of it blocks
    // the head needs the full round that follows one (ENG-47).
    let outcome = raised.settle(rulings).outcome;
    if outcome.interdiff && open_blocking(&outcome) == 0 {
        return Err(
            "the rulings leave its interdiff round no open blocking finding, so a full round of \
             the head is due"
                .to_owned(),
        );
    }
    review_gate::parse_consulted(&kept.consulted)
        .map_err(|e| format!("the earlier review's consulted agents do not read: {e}"))?;

    Ok(())
}

/// Weighs `kept` against a review of `head` under `dispatch`, the
/// dispatch file's text, and the stakeholder's `rulings`.
#[must_use]
pub fn weigh_kept(kept: &Kept, head: &str, dispatch: &str, rulings: &Rulings) -> Verdict {
    match refusal(kept, head, dispatch, rulings) {
        Ok(()) => Verdict::Reused,
        Err(why) => Verdict::Fresh(why),
    }
}

/// Weighs what the earlier review kept in `dir` against a review of
/// `head` under `dispatch`, the dispatch file's text, and `rulings`.
#[must_use]
pub fn weigh(dir: &Path, head: &str, dispatch: &str, rulings: &Rulings) -> Verdict {
    match read(dir) {
        Ok(kept) => weigh_kept(&kept, head, dispatch, rulings),
        Err(why) => Verdict::Fresh(why),
    }
}

#[cfg(test)]
mod tests;
