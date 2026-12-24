//! What a review does with the stakeholder's rulings (ENG-37): it reads
//! them before any agent runs, tracks its findings beside the previous
//! review's, keeps its review outcome as raised and writes the one with
//! the rulings applied.

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::Ordering;

use review_gate::ReviewOutcome;

use super::{Prepared, Written};
use crate::findings::{self, identity};
use crate::rulings::{RAISED, Raised, Rulings, Settled};
use crate::{OUTCOME, interdiff, leak};

/// The rulings in the file `path`; none when no file is named.
///
/// # Errors
///
/// Fails naming the file when it does not read.
pub(super) fn read(path: Option<&str>) -> Result<Rulings, String> {
    let Some(path) = path else {
        return Ok(Rulings::default());
    };
    let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    Rulings::parse(&text).map_err(|e| format!("{path}: {e}"))
}

/// Tracks `outcome`'s findings, `weighings` holding each generalist's,
/// beside the previous review's when `p` has them: writes them to
/// [`findings::FINDINGS`] and [`findings::FINDINGS_NOTES`] and adds what
/// changed to the summary; returns the review outcome as raised, a
/// blocking finding beside each that stalled and needs a stakeholder
/// ruling.
///
/// # Errors
///
/// Fails when the findings cannot be written.
pub(super) fn follow(
    written: &Written,
    p: &Prepared,
    mut outcome: ReviewOutcome,
    weighings: &BTreeMap<String, String>,
) -> Result<Raised, String> {
    let found = findings::attributed(&outcome.findings, weighings, &p.plan);
    let run = p.id.head.as_deref().unwrap_or("unknown head");
    let previous = p.previous.as_deref();
    let mut tracking = findings::track(&found, previous, run, &|path| {
        findings::cited(written.workdir, path)
    });
    let mut handles: Vec<Option<String>> = found
        .iter()
        .map(|(f, agent)| findings::handle_of(agent, &identity::of_finding(f)))
        .collect();
    if let Some(i) = p.mode.interdiff() {
        let before = previous.unwrap_or_default();
        interdiff::carry(&mut tracking, &mut outcome, before, i);
        // A carried finding keeps the handle it had, whatever its text
        // says of it now.
        let carried = interdiff::carried_findings(before, i);
        handles.extend(carried.into_iter().map(findings::Tracked::handle));
    }
    outcome.summary.push_str(&findings::summary(&tracking));
    written.json(findings::FINDINGS, &tracking.kept)?;
    written.text(
        findings::FINDINGS_NOTES,
        &findings::markdown(&tracking, &p.rulings),
    )?;

    Ok(Raised::of(outcome, handles, findings::stalled(&tracking)))
}

/// Writes `raised`, and the review outcome with `rulings` applied to it,
/// each failed closed on a leak counted so far.
///
/// # Errors
///
/// Fails when either cannot be written.
pub(super) fn write(
    written: &Written,
    mut raised: Raised,
    rulings: &Rulings,
) -> Result<Settled, String> {
    written.json(RAISED, &raised)?;
    let leaked = written.leaks.load(Ordering::SeqCst);
    if leaked > 0 {
        leak::fail_closed(&mut raised.outcome, leaked);
        written.json(RAISED, &raised)?;
    }
    let settled = raised.settle(rulings);
    written.json(OUTCOME, &settled.outcome)?;

    Ok(settled)
}
