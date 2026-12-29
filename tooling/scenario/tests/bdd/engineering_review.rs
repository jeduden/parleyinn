//! The ENG-28 and ENG-37 to ENG-41 steps: the review workflow runs the
//! review's agents by code, keeps them away from the reviewer app's key,
//! carries findings and spend from one review to the next, holds its runs
//! to the pull request's cap, reuses an answer only under its unchanged
//! key, reads each run as its log stands, each specialist's report line
//! by line and each generalist's weighing whole, and the review gate
//! decides as the requirements say.

use cucumber::gherkin::Step;
use cucumber::{then, when};
use engineering::review_refusals::{Part, review_run_refuses};
use engineering::{outcome, review_workflow};

use crate::World;
use crate::engineering::eng;

#[when(regex = r#"^the review workflow is read from "([^"]+)"$"#)]
fn read_review_workflow(w: &mut World, file: String) -> Result<(), String> {
    eng(w).flow = review_workflow::load(eng(w).checkout()?, &file)?;
    Ok(())
}

#[then(
    regex = r#"^it runs only when the "([^"]+)" workflow completes or a pull request gets a comment, as the default branch defines it$"#
)]
fn runs_after(w: &mut World, name: String) -> Result<(), String> {
    eng(w).flow.runs_after(&name)
}

#[then(
    regex = r#"^the job that runs the review's agents holds no write permission and not the "([^"]+)" key$"#
)]
fn agents_unprivileged(w: &mut World, key: String) -> Result<(), String> {
    let e = eng(w);
    e.key = key;
    // The run logs hold every tool result an agent read: they never
    // leave the job.
    let mut problems = e.flow.agents_unprivileged(&e.key);
    problems.extend(e.flow.run_logs_stay(review_workflow::RUN_LOGS));
    outcome(problems)
}

#[then(
    regex = r#"^that job runs every agent the review bundle dispatches with "([^"]+)", and no agent routes the review$"#
)]
fn agents_run_by(w: &mut World, cmd: String) -> Result<(), String> {
    outcome(eng(w).flow.agents_run_by(&cmd))
}

#[then(
    regex = r"^review-run runs each specialist the review bundle dispatches as its own agent, told to read only its own diff, its part's when the diff runs in parts, and the review context the review bundle wrote for it, which names the review class, the touched ids, its dispatch row, the deterministic findings on its files and the change's ENG-29 record and names, by path, `offset` and `limit`, where to read each touched requirement its files change or name, never its text nor the whole bundle, assembles its report from its run log, writes each generalist a weighing pack of the review class, the touched ids, its specialists' reports whole, the hunk at each place they name, where to read each requirement they cite and the diff of their files, which it is told to read whole in place of the bundle, runs each generalist once its own specialists have ended and the mass failure is decided, and writes the review outcome from what they answered$"
)]
fn review_runs_by_code(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_runs::review_runs_by_code(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run passes each agent a cost cap, its tier's, starts a run only once that cap fits in the pull request's cap beside what the earlier reviews spent, what the runs that ended were charged and the caps of the runs still running, none at all when the earlier reviews reached it, starts a generalist whose tier's cap can no longer fit once half that cap is left, passed what is left as its cap, charges a run paid for that left no result the cap it was passed and one whose result reported no cost nothing, names each agent it did not start over budget, so the review requests changes, and keeps what the pull request's reviews spent$"
)]
fn review_run_caps_cost(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let mut problems = engineering::review_controls::caps_problems(eng(w).checkout()?, work.path());
    problems.extend(engineering::review_spend::cap_problems(
        eng(w).checkout()?,
        &work.path().join("spend"),
    ));
    problems.extend(engineering::review_reserve::reserve_problems(
        eng(w).checkout()?,
        &work.path().join("reserve"),
    ));
    outcome(problems)
}

#[then(
    regex = r"^review-run starts no generalist once more than a third of the dispatched specialists, those a cost cap stopped or kept from starting among them and none that stated its report and read only part of its diff, ended without an accepted report, and opens the review outcome with a blocking finding naming the mass failure$"
)]
fn review_run_breaks(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let mut problems = engineering::review_controls::breaker_problems(
        eng(w).checkout()?,
        &work.path().join("breaker"),
    );
    problems.extend(engineering::review_controls::unread_problems(
        eng(w).checkout()?,
        &work.path().join("unread"),
    ));
    outcome(problems)
}

#[then(
    regex = r"^review-run waits with backoff before it runs again an agent the API turned away as overloaded or rate-limited, runs it a third time at most, leaves it a named gap when no deadline is left to wait, and never runs again one a cost cap stopped, whose credential was refused or that was charged$"
)]
fn review_run_backs_off(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_controls::retry_problems(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run runs a specialist whose diff is past its split limit in parts, each on whole files of its diff, merges their reports into its one report, reads a part cut off at its turn budget after it read its whole part as it stands, and fails the review naming a part that did not run, so the gate posts nothing$"
)]
fn review_runs_in_parts(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_parts::review_runs_in_parts(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run reads a generalist's weighing from its whole run log, so a finding it stated before a final answer that only names its scope is kept, one whose place it spelled in the pull request's tree is kept at its path in the repository, keeps a blocking finding beside a nit it stated later at its place, and itself decides partial a weighing that weighs no finding at a place its specialist reported nor covers it in a range of at most 20 lines, naming that place in a blocking finding and the generalist as not reviewed, whatever the generalist says of its scope, once it asked the generalist once more, in the same review, to weigh that place alone: a nit so answered there approves with the finding it answered elsewhere kept and the question's cost in the review's spend, and a line that withdraws a blocking finding it answered elsewhere is not taken$"
)]
fn review_run_reads_whole_weighings(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(
        engineering::review_weighings::review_run_reads_whole_weighings(
            eng(w).checkout()?,
            &work.path().join("whole"),
        ),
    )?;
    outcome(
        engineering::review_skipped::review_run_asks_for_skipped_places(
            eng(w).checkout()?,
            &work.path().join("skipped"),
        ),
    )
}

#[then(
    regex = r"^review-run tells a generalist to read its specialists' reports from their files, passing on none of their text, and stores no partial weighing, so a review given the answer store takes the specialist's answer and runs the generalist again$"
)]
fn review_run_points_to_report_files(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let mut problems = engineering::review_weighings::review_run_points_to_report_files(
        eng(w).checkout()?,
        &work.path().join("files"),
    );
    problems.extend(
        engineering::review_weighings::review_run_keeps_no_partial_weighing(
            eng(w).checkout()?,
            &work.path().join("store"),
        ),
    );
    outcome(problems)
}

#[then(
    regex = r"^review-run assembles each specialist's report from the finding, revision and withdrawal lines of its run log in order, ended with the outcome line it answered or one derived from its lines when it answered none or one its lines contradict: a revision replaces the finding at its place and one at a place with none stands as the finding it states, a withdrawal removes its finding and one of nothing leaves a note set aside and counted, a revision that moves a finding is kept at its new place in no form, the finding standing at its old, and the lines that do not read and name no file and line past the tenth of one report are counted together in one more$"
)]
fn review_run_assembles_reports(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_assembly::review_run_assembles_reports(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run reads every specialist's run log whatever result it ended with and decides from its Read calls whether it read its whole diff: one that read part of its diff is named partial with the lines it did not read, so the gate posts the request for changes, a line saying it is no finding is set aside and listed in review/ignored.json, a finding line off its form is read as the finding it states and its slip listed there and counted apart, and a finding-shaped line that does not read and names no file and line is its own blocking finding beside the finding kept$"
)]
fn review_run_reads_every_log(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_logs::review_run_reads_logs(
        eng(w).checkout()?,
        work.path(),
        &engineering::review_logs::Mode::READING,
    ))
}

#[then(
    regex = r"^review-run reads a specialist's run log as it stands, however its run ended: one cut off at its turn budget or killed at its deadline after reading its whole diff is consulted and the review decided on its finding, one cut off before it stated any line or an outcome is named partial, never a clean pass, and one whose log holds no model call did not run, runs once more as it cost nothing, and the gate posts nothing$"
)]
fn review_run_reads_a_log_as_it_stands(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_logs::review_run_reads_logs(
        eng(w).checkout()?,
        work.path(),
        &engineering::review_logs::Mode::ENDINGS,
    ))
}

/// The refusals check run on its parts `parts` alone.
fn refusals(w: &mut World, parts: &[Part]) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(review_run_refuses(eng(w).checkout()?, work.path(), parts))
}

#[then(
    regex = r"^review-run keeps a specialist's finding that cites an id no requirement or invariant has in its report at its place, marked in no form, beside the finding it keeps, lists it in review/ignored.json and counts it apart in the summary$"
)]
fn review_run_keeps_an_unknown_id_in_no_form(w: &mut World) -> Result<(), String> {
    refusals(w, &[Part::Report])
}

#[then(
    regex = r"^review-run reads a generalist's finding line that gives its severity before its place as the finding it states, so one of severity blocking requests changes at its place and a nit there approves, and names a finding line it cannot read, whichever it gives first, in a blocking finding, never dropped, so the review requests changes, once it asked the generalist once more, in the same review, to write that line again in form: a nit so written at its place approves with the question's cost in the review's spend, and a blocking one written again as a nit is not taken$"
)]
fn review_run_names_an_unread_line(w: &mut World) -> Result<(), String> {
    refusals(w, &[Part::Weighing])?;
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(
        engineering::review_severities::review_run_reads_severity_first(
            eng(w).checkout()?,
            &work.path().join("first"),
        ),
    )?;
    outcome(engineering::review_restated::review_run_asks_once_more(
        eng(w).checkout()?,
        &work.path().join("again"),
    ))
}

#[then(
    regex = r"^review-run reads a generalist's line at a place that gives dropped or none as the dropped line it states and counts it in the summary, and keeps a finding of severity note as blocking but stores no answer holding one, so a review given the answer store runs that generalist again$"
)]
fn review_run_reads_severities(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_severities::review_run_reads_severities(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run hands a generalist each line it keeps in no form in a specialist's report to weigh as it states: a weighing that answers it nowhere is partial, naming its place in a blocking finding and the generalist as not reviewed, one that drops it approves with the line counted in the summary, and one that keeps it as blocking requests changes on it$"
)]
fn review_run_hands_kept_lines(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_unformed::review_run_hands_kept_lines(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run runs once a specialist that was charged though a line of its log does not read and names no file and line, and the gate posts the request for changes that review makes rather than failing$"
)]
fn review_run_runs_a_refused_report_once(w: &mut World) -> Result<(), String> {
    refusals(w, &[Part::Runs])
}

#[then(
    regex = r"^review-run writes each dispatched agent left without an accepted report beside the review outcome and names it not reviewed, as it does one that read only part of its diff or stated a line that does not read and names no file and line, and a review resumed from that list runs again that agent, each agent whose answer key changed and each generalist whose specialist runs again, keeps every agent whose key is unchanged on a new commit, keeps nothing across a changed file every key reads, and approves as a full run would$"
)]
fn review_run_resumes(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let mut problems =
        engineering::review_resume::review_resumes(eng(w).checkout()?, &work.path().join("resume"));
    problems.extend(
        engineering::review_logs::review_run_lists_what_it_did_not_review(
            eng(w).checkout()?,
            &work.path().join("listed"),
        ),
    );
    outcome(problems)
}

#[then(
    regex = r"^review-run given an answer store takes every accepted answer stored under an unchanged key, runs on a new commit only the specialist whose diff changed and its generalist, never stores a report holding a line that does not read and names no file and line, and runs again an agent whose stored report fails the report check$"
)]
fn review_run_answer_store(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_answers::review_answers(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run removes the answer stored under a key on request and no other, so a review given the store runs that agent again and nothing else$"
)]
fn review_run_drops_an_answer(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_answers::review_drops(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run names a blocking finding kept in three reviews in a row with its cited file unchanged stalled in a blocking finding of its own, as needing a stakeholder ruling$"
)]
fn review_run_names_rulings(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_answers::review_rulings(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^review-run carries the findings of the previous review of a pull request from the newest artifact under the pull request's own name that a run of main's review workflow uploaded, refuses and counts an artifact of that name from any other run, names a findings file past 1 MiB or one that does not read, and the review job fetches them before the Claude Code OAuth token is staged, passes them as --previous, scrubs the findings it kept and keeps them for 90 days for the next review, and says in the job summary which earlier review it carried or that it found none$"
)]
fn review_carries_findings(w: &mut World) -> Result<(), String> {
    outcome(engineering::review_previous::review_carries_findings(
        eng(w).checkout()?,
    )?)
}

#[then(
    regex = r"^a review that a stakeholder's pull-request comment brought runs no agent when an earlier review of the same head, from a run behind the spend it trusts, kept its review outcome under the same dispatch and left no dispatched agent without an accepted report and, the stakeholder rulings applied, needs no full round: each review keeps its review outcome as raised, the agents it consulted, its run id, its gaps and its dispatch among its reports, the comment's review takes them as its own, states the deterministic findings again and applies the stakeholder rulings, says in the job summary whether it reused one and runs its agents when it did not, and waits for a running review of its pull request, cancelling none, and the review bundle writes an agent the same bundle and review context whatever the stakeholder's comments say, with no finding that turns on consent and with the sentence that says consent is the review gate's check$"
)]
fn review_reuses_a_verdict(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let mut problems = engineering::review_verdict::review_reuses_a_verdict(eng(w).checkout()?)?;
    // The reuse is sound only while a comment changes nothing an agent
    // read.
    problems.extend(engineering::review_consent::consent_problems(
        eng(w).checkout()?,
        work.path(),
    ));
    outcome(problems)
}

#[then(
    regex = r"^review-run sums what each earlier review of a pull request spent from every artifact under the pull request's own name that a run of main's review workflow uploaded, an earlier attempt of its own run's included, refuses and counts an artifact of that name from any other run, names a spend file past 1 KiB or one that does not read, and the review job fetches them before the Claude Code OAuth token is staged, looks each up by that name and never lists every artifact of the repository, fails on a run behind one it cannot look up, passes the sum as --spent-before, scrubs what this review spent and keeps it for 90 days for the next review, under that name and replacing none, however the review ended, and says in the job summary how many earlier reviews it summed and what they spent or that it found none$"
)]
fn review_carries_spend(w: &mut World) -> Result<(), String> {
    outcome(engineering::review_spend::carry_problems(
        eng(w).checkout()?,
    )?)
}

#[then(
    regex = r"^a stakeholder ruling, a line of a code owner's unedited comment that no app posted, one comment holding one or several, settles the findings it names by their finding handle, in a review and in one that reuses a review outcome with no agent run: the posted review shows the finding handle of each finding an agent raised, a settled finding is a nit and never stalled, a full round approves once no other finding blocks, no ruling settles the finding on an agent that did not run, the rulings are kept from every agent, outside the trees they read, and each line that settles nothing in a comment that starts as one, anyone else's included, is counted in the job summary with why$"
)]
fn a_ruling_settles_a_finding(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let checkout = eng(w).checkout()?;
    let mut problems = engineering::review_rulings::review_settles(checkout, work.path())?;
    let comments = work.path().join("comments");
    std::fs::create_dir(&comments).map_err(|e| format!("make {}: {e}", comments.display()))?;
    problems.extend(engineering::review_collect::ruling_comment_problems(
        checkout, &comments,
    )?);
    outcome(problems)
}

#[when(regex = r"^the review workflow runs, whatever the review's end$")]
fn review_workflow_runs(w: &mut World) -> Result<(), String> {
    let job = engineering::review_usage::review_job(eng(w).checkout()?)?;
    eng(w).job = job;
    Ok(())
}

#[then(
    regex = r"^it writes the token-usage report after the review with always\(\) by review-run usage, a step that fails open, and the scrub of the Claude Code OAuth token covers review/usage$"
)]
fn usage_step_runs(w: &mut World) -> Result<(), String> {
    outcome(engineering::review_usage::run_problems(&eng(w).job))
}

#[then(
    regex = r"^a review the workflow reuses runs no agent and writes no report, and review-run usage, given the staged credential, scrubs every text it prints and writes of the Claude Code OAuth token itself and fails the job on a form found$"
)]
fn usage_report_reuse_and_scrub(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let mut problems = engineering::review_usage::reuse_problems(&eng(w).job);
    problems.extend(engineering::review_usage::scrubbed_problems(work.path()));
    outcome(problems)
}

#[then(
    regex = r"^the workflow keeps both files for 90 days as an artifact named for the pull request only after the scrub of the Claude Code OAuth token covered them and succeeded$"
)]
fn usage_report_kept(w: &mut World) -> Result<(), String> {
    outcome(engineering::review_usage::keep_problems(&eng(w).job))
}

#[then(
    regex = r"^given a review whose agents' run logs hold results with their model usage, review-run usage writes review/usage/usage.json and a self-contained review/usage/report.html with no script and no network, each run's agent, tier, part, model, turns, duration, outcome, tokens by class, cost from its result, bytes handed and files read, the review's cost by token class and tier, the cost cap used and the requirement ids repeated across review contexts and the bundle written to each generalist$"
)]
fn usage_report_written(_w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_usage::report_problems(work.path()))
}

#[then(
    regex = r"^given the previous review's usage report from main's review workflow's artifacts it compares the two reviews$"
)]
fn usage_report_compares(_w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_usage::compare_problems(work.path()))
}

#[then(
    regex = r"^a log, a previous report or a write that fails is a counted warning and a note on the page, and the review does not fail$"
)]
fn usage_report_fails_open(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_usage::fail_open_problems(
        eng(w).checkout()?,
        work.path(),
    )?)
}

#[then(
    regex = r"^review-run decides an interdiff round only when the previous review of the pull request left an open blocking finding, one no stakeholder ruling settled, with its head an ancestor or equal and its file diff digests kept, dispatches only the files whose diff digest over added and removed lines changed, carries the open findings on the others as they stood, checks a settled finding again or carries it with the open ones, telling no agent that it is settled, and says its mode in the job summary, and names and counts a round record that does not read, never taking it for an empty one, and makes a full round of a review that dispatches no file or whose previous review did not complete its agents$"
)]
fn review_decides_an_interdiff_round(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_interdiff::interdiff_problems(
        eng(w).checkout()?,
        work.path(),
    )?)
}

#[then(
    regex = r"^an interdiff round that leaves no open blocking finding is followed in the same run by a full round on that head, and the review gate approves from no interdiff round$"
)]
fn interdiff_round_is_followed_by_a_full_one(_w: &mut World) -> Result<(), String> {
    let mut problems = engineering::review_interdiff::decision_problems();
    problems.extend(engineering::review_interdiff::gate_problems());
    outcome(problems)
}

#[then(
    regex = r"^review-run runs no more an agent whose gap recurred the same way in two resumes in a row, and names it stalled in a blocking finding so a person acts$"
)]
fn review_run_stalls(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_answers::review_stalls(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^its agents can write nothing: review-run allows them Read, Glob and Grep alone, each runs with the text of the skills its definition names, and one naming a missing skill does not run$"
)]
fn agents_write_nothing(w: &mut World) -> Result<(), String> {
    let dir = testkit::TempDir::new().map_err(|e| e.to_string())?;
    outcome(engineering::review_evaluation::named_skill_loads(
        dir.path(),
    )?)?;
    outcome(
        eng(w)
            .flow
            .agents_write_nothing(&review_workflow::RUN_TOOLS),
    )
}

#[then(
    regex = r#"^no step that runs an agent holds the "([^"]+)" token: one step in each agent job stages it where no agent reads it, review-run refuses its agents every read of the staged credential's directory by name, of the process, system and device files and outside their trees, and every file an agent job uploads waits for a scrub of that token$"#
)]
fn token_kept_from_agents(w: &mut World, token: String) -> Result<(), String> {
    let mut problems = review_workflow::every_workflow_keeps_the_token(eng(w).checkout()?, &token)?;
    problems.extend(review_workflow::Workflow::reads_refused(
        review_eval::runner::DISALLOWED,
        review_eval::runner::SETTINGS,
    ));
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    problems.extend(engineering::review_leak::review_run_refuses_the_credential(
        eng(w).checkout()?,
        work.path(),
    ));
    outcome(problems)
}

#[then(
    regex = r"^every text the review writes, prints or uploads is scrubbed of that token: review-run, its agents' output holding the token, leaves it in no file under review/ and in no line it prints$"
)]
fn review_run_scrubs(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_leak::review_run_scrubs_what_it_writes(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(
    regex = r"^a review in which an agent's output held that token requests changes, naming the leak in a blocking finding, and fails, so nothing is posted$"
)]
fn review_run_fails_closed(w: &mut World) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    outcome(engineering::review_leak::review_run_fails_closed_on_a_leak(
        eng(w).checkout()?,
        work.path(),
    ))
}

#[then(regex = r#"^only one job holds the "([^"]+)" key, and it runs no agent$"#)]
fn key_held_apart(w: &mut World, key: String) -> Result<(), String> {
    let e = eng(w);
    e.key = key;
    e.flow.key_held_apart(&e.key)
}

#[then(regex = r"^that job runs only after the agents' job succeeded$")]
fn key_job_after_agents(w: &mut World) -> Result<(), String> {
    let e = eng(w);
    outcome(e.flow.key_job_after_agents(e.key()?)?)
}

#[then(regex = r#"^that job decides the review with "([^"]+)"$"#)]
fn key_job_runs(w: &mut World, cmd: String) -> Result<(), String> {
    let e = eng(w);
    e.flow.key_job_runs(e.key()?, &cmd)
}

#[then(regex = r#"^that job posts its decision as the "([^"]+)" check$"#)]
fn key_job_posts_check(w: &mut World, check: String) -> Result<(), String> {
    let e = eng(w);
    outcome(e.flow.key_job_posts_check(e.key()?, &check)?)
}

#[then(
    regex = r#"^a review gate that fails to decide, in the job that holds the "([^"]+)" key, says why in the summary of the check it fails: its own error, which names each dispatched agent that did not run with the reason the review outcome gives, and for a review a cost cap kept agents out of what the pull request's reviews cost, the cap and how what they spent is reset$"#
)]
fn gate_says_why(w: &mut World, key: String) -> Result<(), String> {
    let work = testkit::TempDir::new().map_err(|e| format!("make a work directory: {e}"))?;
    let e = eng(w);
    let mut problems = engineering::review_capped::check_problems(&e.flow, &key)?;
    problems.extend(engineering::review_capped::capped_problems(
        e.checkout()?,
        work.path(),
    ));
    outcome(problems)
}

#[then(
    regex = r"^every language the repository's source and configuration are written in has its specialist$"
)]
fn every_language_has_its_specialist(w: &mut World) -> Result<(), String> {
    outcome(engineering::review_languages::every_language_has_its_specialist(eng(w).checkout()?))
}

#[then(
    regex = r"^every agent the review bundle can dispatch is defined, specialists at low effort, generalists at medium and their deep instances each naming its own effort, model and turn budget$"
)]
fn review_agents_defined(w: &mut World) -> Result<(), String> {
    outcome(engineering::review_agents::every_dispatched_agent_is_defined(eng(w).checkout()?))
}

#[then(regex = r"^the review gate decides:$")]
fn review_gate_decides(_w: &mut World, step: &Step) -> Result<(), String> {
    let table = step.table.as_ref().ok_or("the step has no table")?;
    outcome(review_workflow::gate_decides(&review_workflow::table_rows(
        &table.rows,
    )?))
}
