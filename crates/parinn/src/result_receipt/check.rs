//! `check`'s work (ENG-44): what a result receipt is held to, with no
//! network, no agent and no model credential. A refusal stops the
//! receipt; a gap is a check the receipt does not answer, which the
//! forge runner runs. Each is named with its reason (I6).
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
use super::receipt::{OWN_CHECK, Outcome, Receipt};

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

    report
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
    out.extend(follows(body.follows, inputs.follows));

    out
}

/// Whether two results name one check.
fn duplicated(results: &[Outcome]) -> bool {
    results
        .iter()
        .enumerate()
        .any(|(i, r)| results[..i].iter().any(|o| o.name == r.name))
}

/// The refusal an earlier receipt the receipt names, and the one given,
/// call for.
fn follows(named: Option<Digest>, given: Option<&[u8]>) -> Option<String> {
    let named = named?;
    match given {
        None => Some("the earlier receipt it names is not given".to_owned()),
        Some(bytes) if Digest::of(&[bytes]) != named => {
            Some("the earlier receipt given is not the one it names".to_owned())
        }
        Some(_) => None,
    }
}

/// How well an evidence class answers a check (LANE-05); one this check
/// does not know answers as a claim does.
fn rank(class: &str) -> u8 {
    u8::from(class == OWN_CHECK)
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
        return Some(format!(
            "its evidence class {} is below {OWN_CHECK}",
            result.evidence_class
        ));
    }

    None
}

#[cfg(test)]
mod tests;
