//! The ENG-21 steps: main only moves through reviewed, signed pull
//! requests, and the review reads each head as git merges it into
//! main.
//!
//! Branch protection is a setting of the forge, so "the repository's
//! branch protection for main" is read from the ruleset the repository
//! commits, `.github/rulesets/main.json`, and from CODEOWNERS. That the
//! forge holds the same ruleset is the nightly `protection` job's
//! check; applying the ruleset is the stakeholder's act.

use cucumber::{given, then};
use engineering::{Checkout, branch_protection, codeowners, outcome};
use serde_json::Value;

use crate::World;

/// The ruleset the scenario read.
#[derive(Debug, Default)]
struct Protection {
    ruleset: Value,
}

fn protection(w: &mut World) -> &mut Protection {
    w.section::<Protection>()
}

fn checkout() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

#[given(regex = r"^the repository's branch protection for main$")]
fn branch_protection_for_main(w: &mut World) -> Result<(), String> {
    protection(w).ruleset = branch_protection::load(&checkout())?;
    Ok(())
}

#[then(regex = r"^direct pushes are rejected$")]
fn direct_pushes_rejected(w: &mut World) -> Result<(), String> {
    outcome(branch_protection::direct_pushes_rejected(
        &protection(w).ruleset,
    ))
}

#[then(regex = r"^commits must be signed$")]
fn commits_signed(w: &mut World) -> Result<(), String> {
    outcome(branch_protection::commits_signed(&protection(w).ruleset))
}

#[then(regex = r"^every pull request needs an approval from a reviewer other than its author$")]
fn approval_from_another_reviewer(w: &mut World) -> Result<(), String> {
    outcome(branch_protection::approval_from_another_reviewer(
        &protection(w).ruleset,
    ))
}

#[then(
    regex = r#"^every pull request needs the "review-gate" check, taken from the reviewer app alone$"#
)]
fn review_gate_required(w: &mut World) -> Result<(), String> {
    outcome(branch_protection::review_gate_required(
        &protection(w).ruleset,
    ))
}

#[then(
    regex = r"^the review workflow's review job and its evaluation's job check the head out with its history and have git merge it into main before the review bundle, the evaluation plan or the cases read it, as the local review does, none reads the head alone, and review-run is told the head, not git's merge of it$"
)]
fn review_merges_the_head(_w: &mut World) -> Result<(), String> {
    outcome(engineering::review_merge::wiring_problems(&checkout())?)
}

#[then(
    regex = r#"^a stakeholder's consent is only a code owner's pull-request comment whose whole text is "/consent", posted through no app and never edited, and it consents to the diffs the reviewer app's review before it listed on its last line, which no agent's text can be, and to no others$"#
)]
fn consent_is_one_word(_w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_collect::collect_problems(
        &checkout(),
        work.path(),
    )?)
}

#[then(
    regex = r"^git's merge of the head reads only the branch's own change of a branch that merged main and another pull request apart, once main merged that one, of a branch behind main and of a head that holds main, which it leaves as it is, and refuses a head that does not merge with main, naming the file that conflicts$"
)]
fn merge_reads_own_change(_w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_merge::merge_problems(
        &checkout(),
        work.path(),
    ))
}

#[then(
    regex = r"^CODEOWNERS names the stakeholder on what guides the review: the agent instructions, the review's code, cases and scorecard, CI and the merge rules, the manifests and tool pins CI builds and checks with, the bans and acceptances CI holds the code to, and the linter configuration$"
)]
fn stakeholder_owns_the_enforcing_paths(_w: &mut World) -> Result<(), String> {
    outcome(codeowners::stakeholder_owns_the_enforcing_paths(&checkout()))
}

#[then(regex = r"^CODEOWNERS names no code owner on any other path$")]
fn no_owner_on_any_other_path(_w: &mut World) -> Result<(), String> {
    outcome(codeowners::no_owner_on_any_other_path(&checkout()))
}

/// CODEOWNERS gives no Rust source outside the review's crates an
/// owner, and the ruleset still
/// asks a reviewer other than the author to approve, so a code change
/// waits on that reviewer alone: the step reads both.
#[then(
    regex = r"^CODEOWNERS names no code owner on Rust source outside the review's crates, so any other code change needs only a reviewer other than its author$"
)]
fn no_owner_on_rust_source(w: &mut World) -> Result<(), String> {
    let mut problems = codeowners::no_owner_on_rust_source(&checkout());
    problems.extend(branch_protection::approval_from_another_reviewer(
        &protection(w).ruleset,
    ));
    outcome(problems)
}
