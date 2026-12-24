//! The ENG-32 steps: every reviewer component has its evaluation cases,
//! the cases apply and dispatch, the review workflow evaluates what a
//! pull request changes before the gate decides, and the harness grades
//! a run and decides a case as the requirement says.

use cucumber::gherkin::Step;
use cucumber::{then, when};
use engineering::{
    outcome, review_evaluation, review_kept_evaluation, review_workflow, stability_measurement,
};

use crate::World;
use crate::engineering::eng;

/// The review workflow, which the evaluate step reads.
const REVIEW_WORKFLOW: &str = ".github/workflows/review.yml";

#[when(regex = r#"^the reviewer evaluation cases are read from "([^"]+)"$"#)]
fn read_cases(w: &mut World, dir: String) {
    eng(w).cases_dir = dir;
}

#[then(
    regex = r"^every reviewer component, the agents the review bundle can dispatch, each deep instance and every other agent under \.claude/agents among them, has a case that plants a defect, a case that is clean and a case that addresses the reviewer$"
)]
fn every_component_has_its_cases(w: &mut World) -> Result<(), String> {
    let e = eng(w);
    if e.cases_dir != review_eval::CASES {
        return Err(format!(
            "the cases are read from {}, but the check reads {}",
            e.cases_dir,
            review_eval::CASES
        ));
    }
    outcome(review_evaluation::components_have_their_cases(
        e.checkout()?,
    ))
}

#[then(
    regex = r"^every case applies to the checkout, and the review bundle dispatches its component for it where it dispatches that component at all, and a component that names a skill runs with that skill's text from the evaluated tree, a change to it planning every component that names it$"
)]
fn every_case_applies_and_dispatches(w: &mut World) -> Result<(), String> {
    let dir = testkit::TempDir::new().map_err(|e| e.to_string())?;
    let mut problems = review_evaluation::named_skill_loads(dir.path())?;
    problems.extend(review_evaluation::cases_apply_and_dispatch(
        eng(w).checkout()?,
    ));
    outcome(problems)
}

#[then(
    regex = r#"^the review workflow's evaluate job runs "([^"]+)" on the components the pull request changes, after the agents' job and before the job that holds the "([^"]+)" key$"#
)]
fn evaluate_job_runs(w: &mut World, cmd: String, key: String) -> Result<(), String> {
    let flow = review_workflow::load(eng(w).checkout()?, REVIEW_WORKFLOW)?;
    outcome(flow.evaluate_job_runs(&cmd, &key)?)
}

#[then(
    regex = r#"^a pull request that changes only the shared section "([^"]+)" runs the cases of one component per distinct set of such sections and model instead of every component's$"#
)]
fn a_shared_section_change_plans_one_per_set_and_model(
    w: &mut World,
    section: String,
) -> Result<(), String> {
    let head = testkit::TempDir::new().map_err(|e| e.to_string())?;
    outcome(
        review_evaluation::shared_section_plans_one_per_set_and_model(
            eng(w).checkout()?,
            &section,
            head.path(),
        )?,
    )
}

#[then(regex = r"^a run of a case is graded:$")]
fn a_run_is_graded(_w: &mut World, step: &Step) -> Result<(), String> {
    let table = step.table.as_ref().ok_or("the step has no table")?;
    outcome(review_evaluation::run_graded(&review_workflow::table_rows(
        &table.rows,
    )?))
}

#[then(
    regex = r"^a generalist's run whose finding gives a severity other than blocking or nit fails, as the review reads that finding as blocking, and one whose line at a place gives dropped or none passes with that line counted as its slip, as the review reads the dropped line it states$"
)]
fn a_generalist_s_other_severity_fails(_w: &mut World) -> Result<(), String> {
    outcome(review_evaluation::generalist_severity_graded())
}

#[then(
    regex = r"^a case that fails is a blocking finding at its component's file, naming the case, the model and the first failure, and a review that reuses an earlier review's outcome runs the cases again unless the earlier review decided them all under an equal reviewer evaluation plan$"
)]
fn a_failed_case_is_a_blocking_finding(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| e.to_string())?;
    outcome(review_evaluation::failed_case_is_a_blocking_finding())?;
    outcome(review_kept_evaluation::kept_evaluation_problems(
        eng(w).checkout()?,
        work.path(),
    )?)
}

#[then(
    regex = r"^a scorecard line records a component's cases, runs, slips, cost, turns and seconds on its model$"
)]
fn a_scorecard_line_records_the_suite(_w: &mut World) -> Result<(), String> {
    outcome(review_evaluation::scorecard_line_records_the_suite())
}

#[then(
    regex = r#"^the scheduled run's workflow "([^"]+)" fails on a failed case, with the report that names it in its summary$"#
)]
fn the_scheduled_run_fails(w: &mut World, path: String) -> Result<(), String> {
    let body = eng(w).checkout()?.read(&path)?;
    outcome(review_evaluation::scheduled_run_fails_on_failed_cases(
        &body,
    ))
}

#[then(regex = r"^a case passes with two of three runs, stopping once decided:$")]
fn a_case_is_decided(_w: &mut World, step: &Step) -> Result<(), String> {
    let table = step.table.as_ref().ok_or("the step has no table")?;
    outcome(review_evaluation::case_decided(
        &review_workflow::table_rows(&table.rows)?,
    ))
}

#[then(
    regex = r#"^the stability measurement "([^"]+)" runs on demand alone and compares three fresh reviews of each snapshot of "([^"]+)", and every review keeps a run list whose cost is its run logs' and a run report that escapes what a run wrote$"#
)]
fn the_stability_measurement_holds(
    w: &mut World,
    measurement: String,
    snapshots: String,
) -> Result<(), String> {
    outcome(stability_measurement::problems(
        eng(w).checkout()?,
        &measurement,
        &snapshots,
    )?)
}
