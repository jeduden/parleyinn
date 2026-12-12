//! The drifts of the review's later rounds (ENG-47): the workflow no
//! longer handing `review-run` the previous round or keeping its own,
//! `review-run` deciding or following a round as it should not, the
//! digest of a file's diff following what it should not, and the
//! review gate approving from an interdiff round.

use super::case;
use crate::{Case, Check, Injection, cargo_lib_test};

/// The workflow and the scripts the cases drift.
const WORKFLOW: &str = ".github/workflows/review.yml";
const FETCH: &str = "scripts/review-previous.sh";
/// The sources the cases drift.
const INTERDIFF: &str = "tooling/review-run/src/interdiff.rs";
const CLI: &str = "tooling/review-run/src/cli.rs";
const GATE: &str = "tooling/review-gate/src/lib.rs";
const CARRY: &str = "tooling/review-run/src/carry.rs";
const DIFF: &str = "tooling/review-bundle/src/diff.rs";

/// The engineering check of how a later round is decided, wired, run
/// and gated.
fn check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_interdiff::tests::the_checkout_s_review_reads_only_what_changed_after_its_first_round",
    )
}

/// The drifts a later round exists to rule out (ENG-47, I6, I2).
pub(super) fn review_interdiff_cases() -> Vec<Case> {
    [
        wiring_cases(),
        decision_cases(),
        run_cases(),
        carry_cases(),
        answer_cases(),
    ]
    .concat()
}

/// The drifts of the workflow and its scripts.
fn wiring_cases() -> Vec<Case> {
    vec![
        case(
            "review-run not given the previous round",
            "ENG-47",
            Injection::replace(WORKFLOW, " $ROUND_ARGS >", " >"),
            check(),
            "not given the previous round",
        ),
        case(
            "the previous head's ancestry never asked of git",
            "ENG-47",
            Injection::replace(FETCH, "merge-base --is-ancestor", "merge-base --octopus"),
            check(),
            "whether the previous head is an ancestor",
        ),
        case(
            "the previous round's flags never handed to the review step",
            "ENG-47",
            Injection::replace(
                FETCH,
                "round_args=\"--round=$dir/round.json --round-ancestor=$ancestor\"",
                "round_args=\"\"",
            ),
            check(),
            "of whether the previous head is an ancestor",
        ),
        case(
            "the round left out of the scrub of the Claude token",
            "ENG-47",
            Injection::replace("scripts/review-scrub.sh", " --path review/round.json", ""),
            check(),
            "round record is not scrubbed",
        ),
        case(
            "the round not kept beside the tracked findings",
            "ENG-47",
            Injection::replace(WORKFLOW, "            review/round.json\n", ""),
            check(),
            "keeps no review/round.json",
        ),
    ]
}

/// The drifts of what the review does with each generalist's answer on
/// the previous head: handing it on, carrying, handing it to a generalist
/// that runs, and counting one with none to carry.
fn carry_cases() -> Vec<Case> {
    vec![
        case(
            "the generalists' answers never handed to review-run",
            "ENG-47",
            Injection::replace(
                FETCH,
                "round_args=\"$round_args --carry=$dir/generalists.json\"",
                "round_args=\"$round_args\"",
            ),
            check(),
            "hands review-run no generalists' answers",
        ),
        case(
            "the generalists' answers left out of the scrub of the Claude token",
            "ENG-47",
            Injection::replace(
                "scripts/review-scrub.sh",
                " --path review/generalists.json",
                "",
            ),
            check(),
            "generalists' answers are not scrubbed",
        ),
        case(
            "the generalists' answers not kept beside the tracked findings",
            "ENG-47",
            Injection::replace(WORKFLOW, "            review/generalists.json\n", ""),
            check(),
            "keeps no review/generalists.json",
        ),
    ]
}

/// The drifts of which generalist is carried, run again or run normally.
fn answer_cases() -> Vec<Case> {
    vec![
        case(
            "a generalist with an open finding of its own at a changed file carried instead of run",
            "ENG-47",
            Injection::replace(
                CARRY,
                ".any(|t| &t.agent == name && interdiff.dispatch.contains(&t.fid.path));",
                ".any(|_| false);",
            ),
            check(),
            "is not run again",
        ),
        case(
            "a generalist with no answer to carry left out, unnamed and uncounted",
            "ENG-47",
            Injection::replace(
                CARRY,
                "(_, _, Err(why)) => out.fallback.push((name.clone(), why)),",
                "(_, _, Err(_)) => {}",
            ),
            check(),
            "does not run it normally, counted",
        ),
        case(
            "a generalist that runs handed none of its answer on the previous head",
            "ENG-47",
            Injection::replace(
                CARRY,
                "    for (name, answer) in &carrying.handed {",
                "    for (name, answer) in carrying.handed.iter().filter(|_| false) {",
            ),
            check(),
            "weighing pack",
        ),
        case(
            "a carried answer not kept for the review after",
            "ENG-47",
            Injection::replace(
                CARRY,
                "        kept.answers = carrying.carried.clone();",
                "        kept.answers = BTreeMap::new();",
            ),
            check(),
            "keep the carried answer",
        ),
        case(
            "the job summary naming no generalist carried",
            "ENG-47",
            Injection::replace(
                CLI,
                "    if !said.is_empty() {\n        add_to_summary_scrubbed(path, said.trim()",
                "    if said.is_empty() {\n        add_to_summary_scrubbed(path, said.trim()",
            ),
            check(),
            "which generalist it carried",
        ),
    ]
}

/// The drifts of the decision and of the digest it reads.
fn decision_cases() -> Vec<Case> {
    vec![
        case(
            "an interdiff round for a previous head that is no ancestor",
            "ENG-47",
            Injection::replace(
                INTERDIFF,
                "    if !ancestor {\n        return Mode::Full(Why::NotAncestor);",
                "    if !ancestor && ancestor {\n        return Mode::Full(Why::NotAncestor);",
            ),
            check(),
            "a head that is no ancestor is a interdiff round",
        ),
        case(
            "an interdiff round for a previous review with no open blocking finding",
            "ENG-47",
            Injection::replace(
                INTERDIFF,
                "    if !findings.iter().any(|t| t.severity == BLOCKING) {",
                "    if findings.is_empty() && findings.iter().any(|t| t.severity == BLOCKING) {",
            ),
            check(),
            "no open blocking finding is a interdiff round",
        ),
        case(
            "an interdiff round that would dispatch no file",
            "ENG-47",
            Injection::replace(
                INTERDIFF,
                "    if dispatch.is_empty() {\n        return Mode::Full(Why::NothingDispatched);",
                "    if dispatch.is_empty() && !dispatch.is_empty() {\n        return Mode::Full(Why::NothingDispatched);",
            ),
            check(),
            "a merge of main that changed no file is a interdiff round",
        ),
        case(
            "a file whose digest is unchanged dispatched again",
            "ENG-47",
            Injection::replace(
                INTERDIFF,
                ".partition(|p| now.get(p).is_some() && now.get(p) == round.files.get(p))",
                ".partition(|p| now.get(p).is_some() && now.get(p) != round.files.get(p))",
            ),
            check(),
            "an interdiff round dispatches",
        ),
        case(
            "a file's digest that follows its hunk places",
            "ENG-47",
            Injection::replace(
                DIFF,
                "        } else if let Some(k) = &key {\n            let text = out.entry(k.clone()).or_default();\n            if line.starts_with(\"index \") {",
                "        } else if let Some(k) = &key {\n            let text = out.entry(k.clone()).or_default();\n            if line.starts_with(\"@@ \") {\n                let _ = writeln!(text, \"{line}\");\n            } else if line.starts_with(\"index \") {",
            ),
            check(),
            "a digest changes with a merge of main",
        ),
    ]
}

/// The drifts of what `review-run` does with the round and of the gate.
fn run_cases() -> Vec<Case> {
    vec![
        case(
            "an interdiff round with no full round to follow it",
            "ENG-47",
            Injection::replace(
                CLI,
                "    if !interdiff::follows_full(&p.mode, done.open_blocking) {",
                "    if p.mode.name() != \"never\" {",
            ),
            check(),
            "is not followed by a full round",
        ),
        case(
            "an interdiff round that carries no open finding",
            "ENG-47",
            Injection::replace(
                CLI,
                "    if let Some(i) = p.mode.interdiff() {\n        interdiff::carry(",
                "    if let Some(i) = p.mode.interdiff().filter(|_| false) {\n        interdiff::carry(",
            ),
            check(),
            "carry the open finding",
        ),
        case(
            "an open finding on a dropped file no specialist checks, lost instead of carried",
            "ENG-47",
            Injection::replace(
                "tooling/review-run/src/round.rs",
                "        for path in &applied.orphaned {",
                "        for path in applied.orphaned.iter().filter(|_| false) {",
            ),
            check(),
            "loses the open finding on a file the pull request dropped",
        ),
        case(
            "a full round of a record that does not read taken for none, uncounted",
            "ENG-47",
            Injection::replace(
                "tooling/review-run/src/round.rs",
                "            full(Why::Unreadable, true, Some(now))",
                "            full(Why::Unreadable, false, Some(now))",
            ),
            check(),
            "counting its unreadable records",
        ),
        case(
            "a review cut off at the cap keeping the digests an interdiff round would trust",
            "ENG-47",
            Injection::replace(
                CLI,
                "        files: if complete {\n            files.clone()\n        } else {\n            BTreeMap::new()\n        },",
                "        files: files.clone(),",
            ),
            check(),
            "keeps digests, or does not count its round",
        ),
        case(
            "the review gate approving from an interdiff round",
            "ENG-47",
            Injection::replace(
                GATE,
                "    if outcome.interdiff && outcome.verdict == APPROVE_VERDICT {\n        return Err(interdiff_approval());\n    }\n",
                "",
            ),
            check(),
            "does not name an approval from an interdiff round malformed",
        ),
    ]
}
