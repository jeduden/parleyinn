//! `check`'s work (ENG-44): what a result receipt is held to, with no
//! network, no agent and no model credential. A refusal stops the
//! receipt; a gap is a check the receipt does not answer, which the
//! forge's CI runs. Each is named with its reason (I6).
//!
//! The review outcome is never an answer: it counts as the pull-request
//! author's own word until the ENG-21 ruling, and the decision code is
//! not yet run again over it, so every report carries a gap named
//! `review`.
//!
//! It holds the receipt to its schema, signature and domain tag, the
//! listed keys and executables, the list of checks, the commit and tree,
//! each own check result to the receipt's tree, and the earlier receipt:
//! its digest, and its answer for every entry on the same bound tree. It
//! does not yet pass the review outcome through the decision code again
//! or accept a token certificate's key.

use audit::entry::{Counter, Kind, Occurrence};
use key::signing::PublicKey;
use record::digest::Digest;
use serde_json::{Value, json};

use super::list::{Check, ListOfChecks};
use super::receipt::{Body, CI_ATTESTED, CLAIM, CheckResult, OWN_CHECK, Receipt, WITNESS_CHECK};

/// The operation each audit entry of a check names.
const OP: &str = "result-receipt check";

/// The gap that stands for the review outcome.
pub(crate) const REVIEW: &str = "review";

/// What a receipt is checked against.
pub(crate) struct Inputs<'a> {
    pub(crate) receipt: &'a [u8],
    pub(crate) list: &'a ListOfChecks,
    /// The keys the default branch lists.
    pub(crate) keys: &'a [PublicKey],
    /// The executable digests the default branch locks.
    pub(crate) executables: &'a [Digest],
    pub(crate) commit: &'a str,
    pub(crate) tree: &'a str,
    /// The default branch's reviewer definitions file's bytes, when
    /// given.
    pub(crate) reviewer_definitions: Option<&'a [u8]>,
    /// The earlier receipt file's bytes, when given.
    pub(crate) follows: Option<&'a [u8]>,
}

/// Why a receipt is refused. Each has a fixed detail for the audit log,
/// which names a check only through its key (I6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The receipt does not read under the strict schema: why.
    Unread(String),
    Signature,
    Key,
    Executable,
    List,
    Commit,
    Tree,
    TwoResults,
    DefinitionsDiffer,
    DefinitionsNotGiven,
    DefinitionsNotNamed,
    EarlierNotGiven,
    EarlierNotNamed,
    /// The earlier receipt does not read: why.
    EarlierUnread(String),
    /// This check's result passes where the earlier receipt's for its
    /// entry on the same tree fails, or the other way round.
    Contradicts(String),
    /// This check's result is an own check on a tree that is not the
    /// receipt's, or on none.
    OffTree(String),
}

impl Refusal {
    /// Its fixed text: the reason itself, or what precedes the check it
    /// names.
    pub(crate) fn detail(&self) -> &'static str {
        match self {
            Self::Unread(_) => "the receipt does not read under the strict schema",
            Self::Signature => {
                "the signature does not verify under the result receipt's domain tag"
            }
            Self::Key => "the signing key is not one the default branch lists",
            Self::Executable => "the executable digest is not one the default branch locks",
            Self::List => "the list of checks is not the default branch's",
            Self::Commit => "the commit is not the head under check",
            Self::Tree => "the tree is not the head's tree",
            Self::TwoResults => "a check has two results",
            Self::DefinitionsDiffer => "the reviewer definitions are not the default branch's",
            Self::DefinitionsNotGiven => {
                "the receipt names reviewer definitions and none are given"
            }
            Self::DefinitionsNotNamed => {
                "the receipt names no reviewer definitions and some are given"
            }
            Self::EarlierNotGiven => "the earlier receipt it names is not given",
            Self::EarlierNotNamed => "the earlier receipt given is not the one it names",
            Self::EarlierUnread(_) => "the earlier receipt does not read",
            Self::Contradicts(_) => {
                "another answer than the earlier receipt's on the same tree, for check"
            }
            Self::OffTree(_) => "an own check result not on the receipt's tree, for check",
        }
    }

    /// The check it names, if it names one.
    pub(crate) fn check(&self) -> Option<&str> {
        match self {
            Self::Contradicts(name) | Self::OffTree(name) => Some(name),
            _ => None,
        }
    }

    /// Its audit entry, counted under `result_receipt_refused` (I6).
    pub(crate) fn occurrence(&self) -> Occurrence<'_> {
        let (kind, counter, detail) =
            (Kind::Rejected, Counter::ResultReceiptRefused, self.detail());
        match self.check() {
            Some(key) => Occurrence::Keyed {
                kind,
                counter,
                operation: OP,
                detail,
                key,
            },
            None => Occurrence::Degraded {
                kind,
                counter,
                operation: OP,
                detail,
            },
        }
    }

    /// What the report and stderr say.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Unread(why) => why.clone(),
            Self::EarlierUnread(why) => format!("{}: {why}", self.detail()),
            Self::Contradicts(name) => format!(
                "it gives another answer for {name}, which the earlier receipt answered on the same tree"
            ),
            Self::OffTree(name) => format!(
                "its result for {name} is an own check on a tree that is not the receipt's, which raises its class"
            ),
            _ => self.detail().to_owned(),
        }
    }
}

/// Why the receipt does not answer a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GapReason {
    Refused,
    NoResult,
    OtherEntry,
    Failed,
    Claim,
    Unrecognized,
    Above,
    Review,
}

impl GapReason {
    /// What the report and stderr say.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::Refused => "the receipt is refused",
            Self::NoResult => "the receipt holds no result for it",
            Self::OtherEntry => "its result is for another entry of the list of checks",
            Self::Failed => "its result failed",
            Self::Claim => "its evidence class claim is below own check",
            Self::Unrecognized => "its evidence class unrecognized is below own check",
            Self::Above => {
                "its evidence class is above own check, which no result receipt may claim (ENG-42)"
            }
            Self::Review => {
                "the review outcome is the pull-request author's own word and the decision code is not run again over it yet"
            }
        }
    }

    /// Its fixed text in the audit log, before the check's name.
    pub(crate) fn detail(self) -> &'static str {
        match self {
            Self::Refused => "a gap, the receipt refused, for check",
            Self::NoResult => "a gap, no result, for check",
            Self::OtherEntry => "a gap, a result for another entry, for check",
            Self::Failed => "a gap, a failed result, for check",
            Self::Claim => "a gap, a claim, for check",
            Self::Unrecognized => "a gap, an unrecognized evidence class, for check",
            Self::Above => "a gap, an evidence class above own check, for check",
            Self::Review => "a gap, the author's own word, for",
        }
    }
}

/// A check the receipt does not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gap {
    pub(crate) name: String,
    pub(crate) why: GapReason,
}

impl Gap {
    /// Its audit entry, counted under `result_receipt_gap` and keyed by
    /// the check's name (I6).
    pub(crate) fn occurrence(&self) -> Occurrence<'_> {
        Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::ResultReceiptGap,
            operation: OP,
            detail: self.why.detail(),
            key: &self.name,
        }
    }
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) refusals: Vec<Refusal>,
    pub(crate) answered: Vec<String>,
    pub(crate) gaps: Vec<Gap>,
}

impl Report {
    /// Whether the receipt is accepted: no refusal. Gaps do not stop it.
    pub(crate) fn accepted(&self) -> bool {
        self.refusals.is_empty()
    }

    /// What `parinn result-receipt check` prints.
    pub(crate) fn to_value(&self) -> Value {
        let refusals: Vec<Value> = self
            .refusals
            .iter()
            .map(|r| json!({"reason": r.reason()}))
            .collect();
        let gaps: Vec<Value> = self
            .gaps
            .iter()
            .map(|g| json!({"name": g.name, "reason": g.why.reason()}))
            .collect();

        json!({
            "accepted": self.accepted(),
            "refusals": refusals,
            "answered": self.answered,
            "gaps": gaps,
        })
    }
}

/// Holds `inputs.receipt` to everything above.
pub(crate) fn check(inputs: &Inputs) -> Report {
    let receipt = match Receipt::parse(inputs.receipt) {
        Ok(receipt) => receipt,
        Err(e) => return refused(inputs.list, vec![Refusal::Unread(e.to_string())]),
    };
    let refusals = refusals(&receipt, inputs);
    if !refusals.is_empty() {
        return refused(inputs.list, refusals);
    }
    let mut report = Report {
        refusals,
        answered: Vec::new(),
        gaps: Vec::new(),
    };
    for check in &inputs.list.checks {
        match gap(check, &receipt.body.results) {
            Some(why) => report.gaps.push(Gap {
                name: check.name.clone(),
                why,
            }),
            None => report.answered.push(check.name.clone()),
        }
    }

    report.gaps.push(review_gap());

    report
}

/// The review outcome is the pull-request author's own word, and the
/// decision code is not yet run again over it (ENG-44), so it never
/// answers.
fn review_gap() -> Gap {
    Gap {
        name: REVIEW.to_owned(),
        why: GapReason::Review,
    }
}

/// A refused receipt answers nothing, so every check is a gap.
fn refused(list: &ListOfChecks, refusals: Vec<Refusal>) -> Report {
    Report {
        refusals,
        answered: Vec::new(),
        gaps: list
            .checks
            .iter()
            .map(|c| Gap {
                name: c.name.clone(),
                why: GapReason::Refused,
            })
            .chain([review_gap()])
            .collect(),
    }
}

/// Every reason to refuse the parsed receipt.
fn refusals(receipt: &Receipt, inputs: &Inputs) -> Vec<Refusal> {
    let body = &receipt.body;
    let held = [
        (receipt.verify().is_err(), Refusal::Signature),
        (!inputs.keys.contains(&receipt.public), Refusal::Key),
        (
            !inputs.executables.contains(&body.executable),
            Refusal::Executable,
        ),
        (body.list_digest != inputs.list.digest, Refusal::List),
        (body.commit != inputs.commit, Refusal::Commit),
        (body.tree != inputs.tree, Refusal::Tree),
        (duplicated(&body.results), Refusal::TwoResults),
    ];
    let mut out: Vec<Refusal> = held
        .into_iter()
        .filter_map(|(refused, why)| refused.then_some(why))
        .collect();
    out.extend(off_tree(body));
    out.extend(reviewer_definitions(
        body.reviewer_definitions,
        inputs.reviewer_definitions,
    ));
    out.extend(follows(body, inputs.follows));

    out
}

/// A refusal for each own check result whose bound tree is not the
/// receipt's: a receipt never raises a result's evidence class (ENG-42).
fn off_tree(body: &Body) -> Vec<Refusal> {
    body.results
        .iter()
        .filter(|r| r.evidence_class == OWN_CHECK && r.tree.as_deref() != Some(&body.tree))
        .map(|r| Refusal::OffTree(r.name.clone()))
        .collect()
}

/// Whether two results name one check.
fn duplicated(results: &[CheckResult]) -> bool {
    results
        .iter()
        .enumerate()
        .any(|(i, r)| results[..i].iter().any(|o| o.name == r.name))
}

/// The refusal the reviewer definitions the receipt names, and the file
/// given, call for.
fn reviewer_definitions(named: Option<Digest>, given: Option<&[u8]>) -> Option<Refusal> {
    match (named, given) {
        (None, None) => None,
        (Some(d), Some(bytes)) if d == Digest::of(&[bytes]) => None,
        (Some(_), Some(_)) => Some(Refusal::DefinitionsDiffer),
        (Some(_), None) => Some(Refusal::DefinitionsNotGiven),
        (None, Some(_)) => Some(Refusal::DefinitionsNotNamed),
    }
}

/// The refusals an earlier receipt the receipt names, and the one given,
/// call for: it is missing, it is not the one named, or it answered an
/// input differently.
fn follows(body: &Body, given: Option<&[u8]>) -> Vec<Refusal> {
    let Some(named) = body.follows else {
        return Vec::new();
    };
    let Some(bytes) = given else {
        return vec![Refusal::EarlierNotGiven];
    };
    if Digest::of(&[bytes]) != named {
        return vec![Refusal::EarlierNotNamed];
    }
    match Receipt::parse(bytes) {
        Ok(earlier) => contradictions(body, &earlier),
        Err(e) => vec![Refusal::EarlierUnread(e.to_string())],
    }
}

/// A refusal for each result bound to a tree that gives another answer
/// for an input the earlier receipt answered, on every entry of the list:
/// the same entry digest on the same bound tree, as a result REC-27's
/// worktree matches bound is (ENG-44). An unbound result names
/// no tree to compare on, so it is compared with no earlier result.
fn contradictions(body: &Body, earlier: &Receipt) -> Vec<Refusal> {
    body.results
        .iter()
        .filter(|r| {
            r.tree.is_some()
                && earlier.body.results.iter().any(|e| {
                    e.entry_digest == r.entry_digest && e.tree == r.tree && e.passed != r.passed
                })
        })
        .map(|r| Refusal::Contradicts(r.name.clone()))
        .collect()
}

/// How well an evidence class answers a check, in LANE-05's order; one
/// this check does not know answers as a claim does.
fn rank(class: &str) -> u8 {
    match class {
        OWN_CHECK => 1,
        WITNESS_CHECK => 2,
        CI_ATTESTED => 3,
        _ => 0,
    }
}

/// Why the receipt does not answer `check`: none when it does.
fn gap(check: &Check, results: &[CheckResult]) -> Option<GapReason> {
    let Some(result) = results.iter().find(|r| r.name == check.name) else {
        return Some(GapReason::NoResult);
    };
    let class = rank(&result.evidence_class);
    if result.entry_digest != check.entry_digest {
        Some(GapReason::OtherEntry)
    } else if !result.passed {
        Some(GapReason::Failed)
    } else if class < rank(OWN_CHECK) && result.evidence_class == CLAIM {
        Some(GapReason::Claim)
    } else if class < rank(OWN_CHECK) {
        Some(GapReason::Unrecognized)
    } else if class > rank(OWN_CHECK) {
        Some(GapReason::Above)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
