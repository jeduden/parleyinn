//! A stakeholder ruling settles a finding (ENG-37). A stakeholder rules
//! by a comment of their own, each line of it one ruling, `ruling:
//! <handle> accepted|rejected — <reason>`, `<handle>` being the finding handle the posted review
//! shows: accepted lets the finding stand, rejected says it is wrong,
//! and either settles it: a settled finding is listed as a nit and is
//! never stalled. `scripts/review-collect-comments.sh` keeps the
//! comments that count and how many lines the others hold, and code alone
//! reads them here: no word of one reaches an agent, and its reason is
//! repeated nowhere. The rulings are read from the comments again on
//! every review, so the review keeps its review outcome as raised,
//! [`RAISED`], and never what a ruling made of it: a ruling whose comment
//! is deleted or edited stops settling. Only a finding with a finding
//! handle, one a reviewing agent raised, can be settled, and the last
//! ruling on it holds. Each line that settled nothing, one a later
//! ruling replaced among them, is counted and the job's summary says why
//! (I6).

use std::collections::BTreeSet;
use std::fs;

use review_gate::{
    APPROVE_VERDICT, BLOCKING, Finding, NIT, REQUEST_CHANGES_VERDICT, ReviewOutcome,
};
use serde::{Deserialize, Serialize};

use crate::findings::Tracked;

/// Where, under the work directory, the review keeps its review outcome
/// as raised, before any ruling settled a finding of it.
pub const RAISED: &str = "review/raised.json";
/// How a ruling is written, as the review tells the stakeholder.
pub const FORM: &str = "ruling: <handle> accepted|rejected — <reason>";

/// What the collecting script keeps of the pull request's comments.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Comments {
    /// The stakeholder's own, that start as a ruling does.
    comments: Vec<Comment>,
    /// How many lines, the empty ones aside, the others that start as one
    /// hold: from someone else, posted through an app, or edited.
    refused: usize,
}

/// One comment of the stakeholder's.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Comment {
    /// When it was made, an RFC 3339 UTC time.
    at: String,
    body: String,
}

/// What a ruling says of its finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The stakeholder lets it stand.
    Accepted,
    /// It is wrong.
    Rejected,
}

impl Kind {
    /// The word a ruling says it by.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }
}

/// The stakeholder's rulings on a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rulings {
    /// The finding handle each ruling names and what it says, one a
    /// line, in order of time and, within a comment, of its lines.
    given: Vec<(String, Kind)>,
    /// How many lines stand in comments that start as a ruling and are
    /// not the stakeholder's own, unedited.
    refused: usize,
    /// How many lines of the stakeholder's are not in [`FORM`].
    malformed: usize,
}

impl Rulings {
    /// The rulings in the file `path`, which the collecting script wrote.
    ///
    /// # Errors
    ///
    /// Fails naming the file when it does not read.
    pub fn read(path: &str) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
        Self::parse(&text).map_err(|e| format!("{path}: {e}"))
    }

    /// Reads the comments the collecting script kept.
    ///
    /// # Errors
    ///
    /// Fails when they do not read as its shape.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut kept: Comments =
            serde_json::from_str(text).map_err(|e| format!("malformed rulings: {e}"))?;
        kept.comments.sort_by(|a, b| a.at.cmp(&b.at));
        let mut out = Self {
            refused: kept.refused,
            ..Self::default()
        };
        for line in kept.comments.iter().flat_map(|c| lines(&c.body)) {
            match ruling(line) {
                Some(ruling) => out.given.push(ruling),
                None => out.malformed += 1,
            }
        }

        Ok(out)
    }

    /// What the stakeholder ruled on the finding `handle` names: the last
    /// ruling on it holds.
    #[must_use]
    pub fn on(&self, handle: Option<&str>) -> Option<Kind> {
        let handle = handle?;
        self.given
            .iter()
            .rev()
            .find(|(named, _)| named == handle)
            .map(|(_, kind)| *kind)
    }

    /// How many of the rulings settled nothing of the findings whose
    /// handles are `held`: those that name none of them, then those a
    /// later ruling on the same finding replaced.
    fn idle(&self, held: &BTreeSet<&str>) -> (usize, usize) {
        let (mut unknown, mut replaced) = (0, 0);
        for (at, (named, _)) in self.given.iter().enumerate() {
            if !held.contains(named.as_str()) {
                unknown += 1;
            } else if self.given[at + 1..].iter().any(|(later, _)| later == named) {
                replaced += 1;
            }
        }

        (unknown, replaced)
    }

    /// Those of `findings`, which a review kept, that are open: no
    /// ruling settled them, so they may still make the next review an
    /// interdiff round (ENG-47).
    #[must_use]
    pub fn open(&self, findings: &[Tracked]) -> Vec<Tracked> {
        findings
            .iter()
            .filter(|t| self.on(t.handle().as_deref()).is_none())
            .cloned()
            .collect()
    }
}

/// The lines of a comment's `body`, the empty ones left out.
fn lines(body: &str) -> impl Iterator<Item = &str> {
    body.split(['\n', '\r']).filter(|l| !l.trim().is_empty())
}

/// The handle and the kind `line` rules by, when it is in [`FORM`], with
/// a reason. The handle may stand in backticks or brackets, as
/// the review shows it, and the dash may be any a keyboard types.
fn ruling(line: &str) -> Option<(String, Kind)> {
    let (word, rest) = line.trim().split_once(':')?;
    let (handle, rest) = rest.trim_start().split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    let end = rest.find(|c: char| !c.is_ascii_alphabetic())?;
    let (said, rest) = rest.split_at(end);
    let kind = [Kind::Accepted, Kind::Rejected]
        .into_iter()
        .find(|k| said.eq_ignore_ascii_case(k.word()))?;
    let reason = ["—", "–", "--", "-"]
        .into_iter()
        .find_map(|dash| rest.trim_start().strip_prefix(dash))?;
    let handle = handle.trim_matches(['`', '[', ']']).to_lowercase();

    (word.eq_ignore_ascii_case("ruling") && !handle.is_empty() && !reason.trim().is_empty())
        .then_some((handle, kind))
}

/// One finding a ruling can settle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rulable {
    pub handle: String,
    pub finding: Finding,
    /// The finding that says it stalled and needs a ruling, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stalled: Option<Finding>,
}

/// A review outcome as raised, before any ruling settled a finding of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Raised {
    /// The review outcome, holding only the findings no ruling can settle.
    pub outcome: ReviewOutcome,
    /// The findings a ruling can settle.
    pub rulable: Vec<Rulable>,
}

/// A review outcome with the stakeholder's rulings applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub outcome: ReviewOutcome,
    /// How many findings a ruling settled.
    pub settled: usize,
    /// How many findings stalled that no ruling settled.
    pub stalled: usize,
    /// How many lines of the comments that start as a ruling settled
    /// nothing, and why.
    ignored: [(usize, &'static str); 4],
}

impl Raised {
    /// The review outcome `outcome` as raised, each of its findings with
    /// its finding handle in `handles`, in their order, one with none no
    /// ruling's to settle; each of `stalls` stands beside the finding
    /// whose handle it has.
    #[must_use]
    pub fn of(
        mut outcome: ReviewOutcome,
        handles: Vec<Option<String>>,
        stalls: Vec<(Option<String>, Finding)>,
    ) -> Self {
        let mut rulable: Vec<Rulable> = Vec::new();
        let mut own = Vec::new();
        let handles = handles.into_iter().chain(std::iter::repeat(None));
        for (finding, handle) in std::mem::take(&mut outcome.findings)
            .into_iter()
            .zip(handles)
        {
            match handle {
                Some(handle) => rulable.push(Rulable {
                    handle,
                    finding,
                    stalled: None,
                }),
                None => own.push(finding),
            }
        }
        for (handle, stall) in stalls {
            REQUEST_CHANGES_VERDICT.clone_into(&mut outcome.verdict);
            match rulable
                .iter_mut()
                .find(|r| Some(&r.handle) == handle.as_ref())
            {
                Some(r) => r.stalled = Some(stall),
                None => own.push(stall),
            }
        }
        outcome.findings = own;

        Self { outcome, rulable }
    }

    /// Reads the review outcome a review kept as raised.
    ///
    /// # Errors
    ///
    /// Fails when it does not read as its shape, or holds a value the
    /// review gate takes in no outcome.
    pub fn parse(text: &str) -> Result<Self, String> {
        let malformed =
            |e: &dyn std::fmt::Display| format!("malformed review outcome as raised: {e}");
        let raised: Self = serde_json::from_str(text).map_err(|e| malformed(&e))?;
        let outcome = serde_json::to_string(&raised.settle(&Rulings::default()).outcome)
            .map_err(|e| malformed(&e))?;
        review_gate::parse_outcome(&outcome).map_err(|e| malformed(&e))?;

        Ok(raised)
    }

    /// The review outcome after `rulings`: each finding one names is a
    /// settled nit that says so and is never stalled, every other one a
    /// reviewing agent raised shows its finding handle, and the outcome
    /// approves when a ruling settled a blocking finding, none is left and
    /// it is not that of an interdiff round, which approves nothing
    /// (ENG-47).
    #[must_use]
    pub fn settle(&self, rulings: &Rulings) -> Settled {
        let mut outcome = self.outcome.clone();
        let (mut settled, mut stalled) = (0, 0);
        let (mut was_blocking, mut to_rule) = (false, false);
        for r in &self.rulable {
            let mut finding = r.finding.clone();
            if let Some(kind) = rulings.on(Some(&r.handle)) {
                settled += 1;
                was_blocking |= finding.severity == BLOCKING;
                finding.severity = NIT.to_owned();
                finding.body = format!(
                    "[{}] settled, {} by a stakeholder ruling: {}",
                    r.handle,
                    kind.word(),
                    finding.body
                );
                outcome.findings.push(finding);
                continue;
            }
            to_rule |= finding.severity == BLOCKING;
            outcome.findings.push(shown(&r.handle, finding));
            if let Some(stall) = &r.stalled {
                stalled += 1;
                outcome.findings.push(shown(&r.handle, stall.clone()));
            }
        }
        if settled > 0 {
            outcome
                .summary
                .push_str(&format!(" Settled by a stakeholder ruling: {settled}."));
        }
        if to_rule {
            outcome.summary.push_str(&format!(
                " To settle a finding, the stakeholder comments only `{FORM}`, one a line for \
                 several, the handle being the one in brackets: accepted lets the finding stand, rejected says it is wrong."
            ));
        }
        if was_blocking && !outcome.interdiff && open_blocking(&outcome) == 0 {
            APPROVE_VERDICT.clone_into(&mut outcome.verdict);
        }
        let held = self.rulable.iter().map(|r| r.handle.as_str()).collect();
        let (unknown, replaced) = rulings.idle(&held);

        Settled {
            outcome,
            settled,
            stalled,
            ignored: [
                (
                    rulings.refused,
                    "from no code owner, posted through an app or edited",
                ),
                (rulings.malformed, "not in the form of one"),
                (unknown, "naming no finding of this review"),
                (replaced, "replaced by a later ruling on the same finding"),
            ],
        }
    }
}

/// `finding` with `handle` before its text, where no agent's text stands.
fn shown(handle: &str, mut finding: Finding) -> Finding {
    finding.body = format!("[{handle}] {}", finding.body);
    finding
}

/// How many findings of `outcome` are blocking.
#[must_use]
pub fn open_blocking(outcome: &ReviewOutcome) -> usize {
    outcome
        .findings
        .iter()
        .filter(|f| f.severity == BLOCKING)
        .count()
}

impl Settled {
    /// The lines the job's summary takes: how many findings a ruling
    /// settled, and how many lines of the comments that start as one did
    /// not, with why, and none of their text.
    #[must_use]
    pub fn lines(&self) -> String {
        let ignored: usize = self.ignored.iter().map(|(n, _)| n).sum();
        let why: Vec<String> = self
            .ignored
            .iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, why)| format!("{n} {why}"))
            .collect();
        let why = if why.is_empty() {
            String::new()
        } else {
            format!(" ({})", why.join("; "))
        };

        format!("settled={}\nrulings_ignored={ignored}{why}\n", self.settled)
    }
}

#[cfg(test)]
mod tests;
