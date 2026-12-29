//! The drifts of how a pull request's reviews share one cost cap
//! (ENG-38) and carry what each spent to the next (ENG-37): what
//! earlier reviews spent ignored, the total not kept or kept without
//! them, and the workflow no longer carrying it from one review to the
//! next; what the review gate says of a review a cost cap kept agents
//! out of (ENG-39); and a generalist started on what is left of the
//! cap.

use super::case;
use crate::{Case, Check, Injection, cargo_lib_test};

/// The workflow the cases drift.
const WORKFLOW: &str = ".github/workflows/review.yml";
/// The script that fetches what earlier reviews spent.
const SCRIPT: &str = "scripts/review-spend.sh";

/// The drifts the pull request's cap exists to rule out (ENG-38,
/// ENG-37, I6).
pub(super) fn review_spend_cases() -> Vec<Case> {
    [
        cap_cases(),
        carry_cases(),
        flight_cases(),
        keep_cases(),
        sum_cases(),
        vec![long_lived_case()],
    ]
    .concat()
}

/// The drifts of the runs in flight: a run started though the tier caps
/// of the runs in flight leave no room for its own, and a run paid for
/// that left no result counted free, or one whose result reported no
/// cost charged its tier's cap.
fn flight_cases() -> Vec<Case> {
    vec![
        case(
            "review-run starting runs whose tier caps the runs in flight already hold",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/controls.rs",
                "ledger.reserved += most;",
                "ledger.reserved += 0.0;",
            ),
            cap_check(),
            "3 runs ran at once, past the 2",
        ),
        case(
            "review-run counting a run paid for that left no result as free",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/retry.rs",
                "    } else if !log.resulted && log.charged().is_some() {\n        most\n",
                "    } else if !log.resulted && log.charged().is_some() {\n        0.0\n",
            ),
            cap_check(),
            "a review with a run cut off unbilled: review/spend.json says",
        ),
        case(
            "review-run charging its tier's cap to a run whose result reported no cost",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/retry.rs",
                "    } else if !log.resulted && log.charged().is_some() {\n",
                "    } else if log.charged().is_some() {\n",
            ),
            cap_check(),
            "a review with a run that reported no cost: review/spend.json says",
        ),
    ]
}

/// The drifts of how a review keeps what it spent for the next: under a
/// name the next never asks for, or in place of what an earlier one kept.
fn keep_cases() -> Vec<Case> {
    vec![
        case(
            "a review's spend kept under a name of its run's attempt, which the next never asks for",
            "ENG-37",
            Injection::replace(
                WORKFLOW,
                "name: review-spend-pr-${{ steps.pull_head.outputs.number }}",
                "name: review-spend-pr-${{ steps.pull_head.outputs.number }}-a${{ github.run_attempt }}",
            ),
            carry_check(),
            "no step uploads what the pull request's reviews spent",
        ),
        case(
            "a rerun's spend replacing what its first attempt kept",
            "ENG-37",
            Injection::replace(
                WORKFLOW,
                "          path: review/spend.json\n",
                "          path: review/spend.json\n          overwrite: true\n",
            ),
            carry_check(),
            "may replace what an earlier one kept",
        ),
    ]
}

/// The drifts of the sum of what each earlier review kept: every artifact
/// of the repository listed to find it, the reviews past the listing's
/// first page left out, another pull request's taken with it, an artifact
/// a paged listing named twice summed twice, a run behind one that cannot
/// be looked up only warned of, and a file of many left out.
fn sum_cases() -> Vec<Case> {
    vec![
        case(
            "what earlier reviews spent looked for among every artifact of the repository",
            "ENG-37",
            Injection::replace(
                SCRIPT,
                "actions/artifacts?name=review-spend-pr-$PULL&per_page=100",
                "actions/artifacts?per_page=100",
            ),
            carry_check(),
            "a review lists every artifact of the repository",
        ),
        case(
            "what earlier reviews spent summed from the listing's first page alone",
            "ENG-37",
            Injection::replace(SCRIPT, "gh api --paginate ", "gh api "),
            carry_check(),
            "never asks GitHub for every artifact of the pull request's own name",
        ),
        case(
            "previous select --of spend taking another pull request's spend by the start of its name",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/previous.rs",
                "        .filter(|a| a.name == wanted && !a.expired)\n        .collect();\n    named.sort_by_key(|a| a.id);\n",
                "        .filter(|a| a.name.starts_with(&wanted) && !a.expired)\n        .collect();\n    named.sort_by_key(|a| a.id);\n",
            ),
            carry_check(),
            "not artifacts 1, 4, 5 and 6",
        ),
        case(
            "previous select --of spend summing an artifact a paged listing named twice",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/previous.rs",
                "    named.dedup_by_key(|a| a.id);\n",
                "",
            ),
            cargo_lib_test(
                "review-run",
                "previous::tests::an_artifact_a_listing_names_twice_is_summed_once",
            ),
            "an_artifact_a_listing_names_twice_is_summed_once",
        ),
        case(
            "a run behind an earlier review's spend that cannot be looked up only warned of",
            "ENG-37",
            Injection::replace(
                SCRIPT,
                "    || fail \"Run $id, behind",
                "    || echo \"::warning::Run $id, behind",
            ),
            carry_check(),
            "goes on past a run it could not look up",
        ),
        case(
            "previous spend reading one file of many",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/previous.rs",
                ".map(|spent| sum + spent)",
                ".map(|spent| spent)",
            ),
            carry_check(),
            "summed spend files of 1.5 and 0.25 USD",
        ),
    ]
}

/// The drift of the bound on how many earlier reviews' spend a review
/// sums: a long-lived pull request's hundreds of reviews refused, so
/// every later review fails.
fn long_lived_case() -> Case {
    case(
        "previous select --of spend refusing a long-lived pull request's hundreds of reviews",
        "ENG-37",
        Injection::replace(
            "tooling/review-run/src/previous.rs",
            "pub const MAX_SPENDS: usize = 1000;",
            "pub const MAX_SPENDS: usize = 100;",
        ),
        carry_check(),
        "did not take all 150 earlier reviews' spend",
    )
}

/// The engineering check of the cap on the checkout's `review-run`.
fn cap_check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_spend::tests::the_checkout_s_review_run_holds_a_pull_request_s_reviews_to_its_cap",
    )
}

/// The engineering check of how the workflow carries the spend.
fn carry_check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_spend::tests::the_checkout_s_review_carries_what_a_pull_request_s_reviews_spent",
    )
}

/// `review-run`'s drifts: the earlier reviews' spend left out of the
/// cap or of the file that keeps it, or the file never kept.
fn cap_cases() -> Vec<Case> {
    vec![
        case(
            "review-run leaving what earlier reviews spent out of the pull request's cap",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/controls.rs",
                "        self.before + own <= self.cap + SLACK\n",
                "        own <= self.cap + SLACK\n",
            ),
            cap_check(),
            "5 runs started, not 1",
        ),
        case(
            "review-run reading --spent-before and dropping it",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/cli.rs",
                "\"spent-before\" => options.spent_before = spent(name, &value)?,",
                "\"spent-before\" => drop(spent(name, &value)?),",
            ),
            cap_check(),
            "5 runs started, not 1",
        ),
        case(
            "review-run keeping a run's cost twice in what it spent",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/cli.rs",
                "&crate::spend::text(usage::charged(runs) + p.earlier),",
                "&crate::spend::text(usage::total(&usage) + usage::charged(runs) + p.earlier),",
            ),
            cap_check(),
            "review/spend.json says",
        ),
        case(
            "review-run never keeping what the pull request's reviews spent",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/spend.rs",
                "    fs::rename(&part, path)\n",
                "    fs::rename(&part, part.with_extension(\"lost\"))\n",
            ),
            cap_check(),
            "review/spend.json: No such file",
        ),
        case(
            "a spend file past its size limit read as what was spent",
            "ENG-37",
            Injection::replace(
                "tooling/review-run/src/spend.rs",
                "    if text.len() > MAX_BYTES {",
                "    if text.len() > MAX_BYTES * 1024 {",
            ),
            carry_check(),
            "took a spend file past the size limit",
        ),
    ]
}

/// The workflow and script drifts: the spend never handed on, kept
/// only after a review that succeeded, or fetched with no origin check
/// or no reading of the file.
fn carry_cases() -> Vec<Case> {
    vec![
        case(
            "a review never given what earlier reviews of its pull request spent",
            "ENG-37",
            Injection::replace(WORKFLOW, " --spent-before \"$SPENT\" \\\n", " \\\n"),
            carry_check(),
            "as --spent-before",
        ),
        case(
            "the spend kept only by a review that did not fail or get cancelled",
            "ENG-37",
            Injection::replace(
                WORKFLOW,
                "        if: always() && steps.scrub.outputs.scrubbed == 'true'\n        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2\n        with:\n          name: review-spend-pr-",
                "        if: steps.scrub.outputs.scrubbed == 'true'\n        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2\n        with:\n          name: review-spend-pr-",
            ),
            carry_check(),
            "reviews spent lacks",
        ),
        case(
            "what earlier reviews spent picked with no check of the run that uploaded it",
            "ENG-37",
            Injection::replace(
                SCRIPT,
                "review-run -- previous select --of spend",
                "review-run -- previous list --of spend",
            ),
            carry_check(),
            "previous select --of spend",
        ),
        case(
            "what earlier reviews spent fetched and never read",
            "ENG-37",
            Injection::replace(
                SCRIPT,
                "previous spend \"${files[@]}\"",
                "previous check \"${files[@]}\"",
            ),
            carry_check(),
            "never reads and sums the file of every earlier review",
        ),
    ]
}

/// The drifts of what the review gate says of a review a cost cap kept
/// agents out of (ENG-39, I6): an agent named without the reason the
/// review outcome gives, the outcome naming it in a form the gate does
/// not read, an error that does not say how the spend is reset, and
/// the check the gate fails left without the gate's error, or given
/// the gate's last line, which after a usage error is the usage.
pub(super) fn review_capped_cases() -> Vec<Case> {
    const LEFT_OUT: &str = "tooling/review-gate/src/left_out.rs";
    let check = || {
        cargo_lib_test(
            "engineering",
            "review_capped::tests::the_checkout_s_gate_says_what_to_do_about_a_review_its_cost_cap_stopped",
        )
    };
    let want = "the_checkout_s_gate_says_what_to_do_about_a_review_its_cost_cap_stopped";
    vec![
        case(
            "the review gate naming an agent that did not run without its reason",
            "ENG-39",
            Injection::replace(
                LEFT_OUT,
                "            Some(why) => write!(f, \"{} ({why})\", self.agent),\n",
                "            Some(_) => f.write_str(&self.agent),\n",
            ),
            check(),
            want,
        ),
        case(
            "the review outcome naming an agent that did not run in a form the gate does not read",
            "ENG-39",
            Injection::replace(
                "tooling/review-run/src/outcome.rs",
                "review_gate::left_out::did_not_run(&name, &why),",
                "format!(\"{name} was not run ({why})\"),",
            ),
            check(),
            want,
        ),
        case(
            "the review gate not saying how what a pull request's reviews spent is reset",
            "ENG-39",
            Injection::replace(
                LEFT_OUT,
                "        format!(\"; {RESET}\")\n",
                "        String::new()\n",
            ),
            check(),
            want,
        ),
        case(
            "the check the review gate fails left without the gate's error",
            "ENG-39",
            Injection::replace(
                super::REVIEW_DECIDE_SCRIPT,
                "failed before deciding: $why. The log of $RUN has the rest.",
                "failed before deciding; the log of $RUN says why.",
            ),
            check(),
            want,
        ),
        case(
            "the check the review gate fails given the gate's last line for its error",
            "ENG-39",
            Injection::replace(
                super::REVIEW_DECIDE_SCRIPT,
                "said=$(grep -m 1 '^review-gate: ' gate-error.txt || tail -n 1 gate-error.txt)",
                "said=$(tail -n 1 gate-error.txt)",
            ),
            check(),
            want,
        ),
    ]
}

/// The drifts of a generalist started on what is left of the pull
/// request's cap (ENG-38): one held to its whole tier's cap again, one
/// started on what is left and not capped at it, and one killed in
/// flight charged its tier's cap, past what it held.
pub(super) fn review_reserve_cases() -> Vec<Case> {
    let check = || {
        cargo_lib_test(
            "engineering",
            "review_reserve::tests::the_checkout_s_review_run_starts_a_generalist_on_what_is_left_of_the_cap",
        )
    };
    let want = "the_checkout_s_review_run_starts_a_generalist_on_what_is_left_of_the_cap";
    vec![
        case(
            "review-run refusing a generalist while half its tier's cap is left",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/controls.rs",
                "            least: runner::reserve_of(kind),\n",
                "            least: runner::budget_of(kind),\n",
            ),
            check(),
            want,
        ),
        case(
            "a generalist started on what is left of the cap and not capped at it",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/run.rs",
                "    runner::cap(&mut command, cap);\n",
                "    runner::cap(&mut command, cap.max(runner::budget_of(kind)));\n",
            ),
            check(),
            want,
        ),
        case(
            "a generalist killed on what was left charged its tier's whole cap",
            "ENG-38",
            Injection::replace(
                "tooling/review-run/src/retry.rs",
                "billed(&done.0.log, held.held())",
                "billed(&done.0.log, review_eval::runner::budget_of(unit.kind))",
            ),
            check(),
            want,
        ),
    ]
}
