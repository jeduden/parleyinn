//! The drifts of how a stakeholder ruling settles a finding (ENG-37),
//! apart from the registry's other cases so its file grows no further.

use super::case;
use super::verdict::weighing_check;
use crate::{Case, Check, Injection, cargo_lib_test};

/// The drifts a ruling's checks exist to rule out (ENG-37, I6): a ruling
/// anyone may write, one that settles what the review says of itself or
/// leaves its finding stalled, and one the review, or a review that
/// reuses a review outcome, never hears of.
pub(super) fn review_ruling_cases() -> Vec<Case> {
    [comment_cases(), settling_cases(), wiring_cases()].concat()
}

/// The engineering check of which comments the script keeps as rulings.
fn comment_check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_collect::tests::the_checkout_s_script_keeps_only_the_stakeholder_s_rulings",
    )
}

/// The engineering check of what the review does with the rulings.
fn settling_check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_rulings::tests::the_checkout_s_review_settles_what_the_stakeholder_ruled_on",
    )
}

/// The drifts of which comment rules.
fn comment_cases() -> Vec<Case> {
    const COLLECT: &str = "scripts/review-collect-comments.sh";
    vec![
        case(
            "a ruling anyone who comments may give",
            "ENG-37",
            Injection::replace(
                COLLECT,
                "[ $all[] | counts | { at, body } ]",
                "[ $all[] | { at, body } ]",
            ),
            comment_check(),
            "keeps the rulings",
        ),
        case(
            "a ruling of someone else dropped with no count",
            "ENG-37",
            Injection::replace(
                COLLECT,
                "refused: (($all | length) - ($kept | length))",
                "refused: 0",
            ),
            comment_check(),
            "keeps the rulings",
        ),
    ]
}

/// The drifts of what a ruling settles.
fn settling_cases() -> Vec<Case> {
    const SETTLE: &str = "tooling/review-run/src/rulings.rs";
    vec![
        case(
            "a ruling that settles an agent that did not run",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/findings.rs",
                "(agent != REVIEW_RUN && !fid.path.starts_with(REVIEW_PATH))",
                "(agent != fid.path)",
            ),
            settling_check(),
            "a ruling settled an agent that did not run",
        ),
        case(
            "a finding settled that still withholds approval",
            "ENG-37",
            Injection::replace(
                SETTLE,
                "                finding.severity = NIT.to_owned();\n",
                "",
            ),
            settling_check(),
            "does not approve",
        ),
        case(
            "a finding shown with no handle to rule on it by",
            "ENG-37",
            Injection::replace(
                SETTLE,
                "    finding.body = format!(\"[{handle}] {}\", finding.body);\n",
                "    let _ = (handle, &mut finding);\n",
            ),
            settling_check(),
            "does not show the handle",
        ),
        case(
            "an interdiff round reused though the rulings leave it nothing blocking",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/verdict.rs",
                "    if outcome.interdiff && open_blocking(&outcome) == 0 {",
                "    if outcome.interdiff && open_blocking(&outcome) > 9 {",
            ),
            weighing_check(),
            "reused an interdiff round the stakeholder rulings leave with nothing blocking",
        ),
    ]
}

/// The workflow and script drifts: rulings never handed on.
fn wiring_cases() -> Vec<Case> {
    vec![
        case(
            "a review never given the stakeholder's rulings",
            "ENG-37",
            Injection::replace(
                ".github/workflows/review.yml",
                " --rulings \"$RUNNER_TEMP/rulings.json\"",
                "",
            ),
            settling_check(),
            "not given the stakeholder's rulings",
        ),
        case(
            "a review outcome reused with no ruling applied to it",
            "ENG-37",
            Injection::replace(
                "scripts/review-verdict.sh",
                "previous settle",
                "previous check",
            ),
            settling_check(),
            "does not settle it by the stakeholder's rulings",
        ),
        case(
            "the rulings' text kept where an agent may read it",
            "ENG-37",
            Injection::replace(
                "scripts/review-collect-comments.sh",
                "> \"$RUNNER_TEMP/rulings.json\"",
                "> rulings.json",
            ),
            settling_check(),
            "outside the trees the agents read",
        ),
    ]
}
