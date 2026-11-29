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
//! This first cut holds the receipt to its schema, signature and domain
//! tag, the listed keys and executables, the list of checks, the commit
//! and tree and the earlier receipt's digest. It does not yet pass the
//! review outcome through the decision code again, accept a token
//! certificate's key or compare an earlier receipt's answers.

use key::signing::PublicKey;
use record::digest::Digest;
use serde_json::{Value, json};

use super::list::{Check, CheckList};
use super::receipt::{CI_ATTESTED, CLAIM, OWN_CHECK, Outcome, Receipt, WITNESS_CHECK};

/// The gap that stands for the review outcome.
pub(crate) const REVIEW: &str = "review";

/// What a receipt is checked against.
pub(crate) struct Inputs<'a> {
    pub(crate) receipt: &'a [u8],
    pub(crate) list: &'a CheckList,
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

/// A check the receipt does not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gap {
    pub(crate) name: String,
    pub(crate) reason: String,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) refusals: Vec<String>,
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
        let refusals: Vec<Value> = self.refusals.iter().map(|r| json!({"reason": r})).collect();
        let gaps: Vec<Value> = self
            .gaps
            .iter()
            .map(|g| json!({"name": g.name, "reason": g.reason}))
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
        Err(e) => return refused(inputs.list, vec![e.to_string()]),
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
            Some(reason) => report.gaps.push(Gap {
                name: check.name.clone(),
                reason,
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
        reason: "the review outcome is the pull-request author's own word and the decision code is not run again over it yet".to_owned(),
    }
}

/// A refused receipt answers nothing, so every check is a gap.
fn refused(list: &CheckList, refusals: Vec<String>) -> Report {
    Report {
        refusals,
        answered: Vec::new(),
        gaps: list
            .checks
            .iter()
            .map(|c| Gap {
                name: c.name.clone(),
                reason: "the receipt is refused".to_owned(),
            })
            .chain([review_gap()])
            .collect(),
    }
}

/// Every reason to refuse the parsed receipt.
fn refusals(receipt: &Receipt, inputs: &Inputs) -> Vec<String> {
    let body = &receipt.body;
    let mut out = Vec::new();
    let mut refuse = |refused: bool, reason: &str| {
        if refused {
            out.push(reason.to_owned());
        }
    };
    refuse(
        receipt.verify().is_err(),
        "the signature does not verify under the result receipt's domain tag",
    );
    refuse(
        !inputs.keys.contains(&receipt.public),
        "the signing key is not one the default branch lists",
    );
    refuse(
        !inputs.executables.contains(&body.executable),
        "the executable digest is not one the default branch locks",
    );
    refuse(
        body.list_digest != inputs.list.digest,
        "the list of checks is not the default branch's",
    );
    refuse(
        body.commit != inputs.commit,
        "the commit is not the head under check",
    );
    refuse(body.tree != inputs.tree, "the tree is not the head's tree");
    refuse(duplicated(&body.results), "a check has two results");
    out.extend(reviewer_definitions(
        body.reviewer_definitions,
        inputs.reviewer_definitions,
    ));
    out.extend(follows(body, inputs.follows));

    out
}

/// Whether two results name one check.
fn duplicated(results: &[Outcome]) -> bool {
    results
        .iter()
        .enumerate()
        .any(|(i, r)| results[..i].iter().any(|o| o.name == r.name))
}

/// The refusal the reviewer definitions the receipt names, and the file
/// given, call for.
fn reviewer_definitions(named: Option<Digest>, given: Option<&[u8]>) -> Option<String> {
    match (named, given) {
        (None, None) => None,
        (Some(d), Some(bytes)) if d == Digest::of(&[bytes]) => None,
        (Some(_), Some(_)) => {
            Some("the reviewer definitions are not the default branch's".to_owned())
        }
        (Some(_), None) => {
            Some("the receipt names reviewer definitions and none are given".to_owned())
        }
        (None, Some(_)) => {
            Some("the receipt names no reviewer definitions and some are given".to_owned())
        }
    }
}

/// The refusals an earlier receipt the receipt names, and the one given,
/// call for: it is missing, it is not the one named, or it answered an
/// input of the same tree differently.
fn follows(body: &super::receipt::Body, given: Option<&[u8]>) -> Vec<String> {
    let Some(named) = body.follows else {
        return Vec::new();
    };
    let Some(bytes) = given else {
        return vec!["the earlier receipt it names is not given".to_owned()];
    };
    if Digest::of(&[bytes]) != named {
        return vec!["the earlier receipt given is not the one it names".to_owned()];
    }
    match Receipt::parse(bytes) {
        Ok(earlier) => contradictions(body, &earlier),
        Err(e) => vec![format!("the earlier receipt does not read: {e}")],
    }
}

/// A refusal for each result that gives another answer for an input the
/// earlier receipt answered: the same entry of the list on the same tree.
fn contradictions(body: &super::receipt::Body, earlier: &Receipt) -> Vec<String> {
    if earlier.body.tree != body.tree {
        return Vec::new();
    }
    body.results
        .iter()
        .filter(|r| {
            earlier
                .body
                .results
                .iter()
                .any(|e| e.entry_digest == r.entry_digest && e.exit_status != r.exit_status)
        })
        .map(|r| {
            format!(
                "it gives another answer for {}, which the earlier receipt answered for this tree",
                r.name
            )
        })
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
fn gap(check: &Check, results: &[Outcome]) -> Option<String> {
    let Some(result) = results.iter().find(|r| r.name == check.name) else {
        return Some("the receipt holds no result for it".to_owned());
    };
    if result.entry_digest != check.entry_digest {
        return Some("its result is for another entry of the list of checks".to_owned());
    }
    if result.exit_status != 0 {
        return Some(format!("its exit status is {}", result.exit_status));
    }
    if rank(&result.evidence_class) < rank(OWN_CHECK) {
        let class = if result.evidence_class == CLAIM {
            CLAIM
        } else {
            "unrecognized"
        };
        return Some(format!("its evidence class {class} is below {OWN_CHECK}"));
    }
    if rank(&result.evidence_class) > rank(OWN_CHECK) {
        return Some(format!(
            "its evidence class is above {OWN_CHECK}, which no result receipt may claim (ENG-42)"
        ));
    }

    None
}

#[cfg(test)]
mod tests;
