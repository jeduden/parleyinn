//! The harness: one run of a component on a world, through the
//! `claude` command line as the review workflow runs it, with the
//! review's reading tools and turn budget, the component as the
//! session's agent, and a model override for a comparison.

use std::path::Path;
use std::time::Duration;

use crate::component::{Component, Kind};
use crate::host::{Command, Host};
use crate::log::{self, RunLog};
use crate::skill;
use crate::world::{PR_HEAD, World};

/// The command line that runs an agent.
pub const PROGRAM: &str = "claude";

/// The tools the review allows every agent, which reads and writes
/// nothing, and the tools it refuses: a specialist's report is assembled
/// from its run log, so no agent needs a writing tool. Its reads of the
/// process, system and device files are refused too: they hold every
/// environment on the machine, the review's own among them (ENG-28).
pub const TOOLS: &str = "Read,Glob,Grep";
pub const DISALLOWED: &str = "Bash,Edit,Write,NotebookEdit,WebFetch,WebSearch,Agent,\
                              Read(//proc/**),Read(//sys/**),Read(//dev/**)";

/// The settings every agent runs with: its file tools refuse any read
/// outside the work directory and the pull request's tree (ENG-28).
/// The staged credential's directory does not rest on this alone:
/// [`crate::credential::confine`] refuses it by name in each agent's
/// `--disallowedTools`. It also excludes every `CLAUDE.md` from the
/// agent's context: the developer workflow in it is thousands of tokens
/// no reviewer uses, and each agent's file states the rules it checks.
pub const SETTINGS: &str = r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true},"claudeMdExcludes":["**/CLAUDE.md"]}"#;

/// The prompt cache every run writes, set in its environment: one hour.
/// Each agent's prefix of 13 to 16 thousand tokens (system prompt, tools,
/// instructions) is the same in every review of one pull request, and a
/// pull request is reviewed several times within the hour (pull request 259:
/// five reviews in about fifty minutes). The hour's cache costs twice the
/// input price to write and a tenth to read, which beats writing the prefix
/// again at 1.25 times for five minutes on each review; a pull request
/// reviewed once pays somewhat more. The variable outranks every setting.
pub const CACHE_TTL: (&str, &str) = ("CLAUDE_CODE_PROMPT_CACHE_TTL", "1h");

/// The most, in US dollars, one specialist's run may spend, passed as
/// `--max-budget-usd`: real specialist runs cost 0.01 to 0.22 each, so
/// this leaves room for a long diff, stops a run gone round in circles,
/// and lets sixteen run at once within a pull request's 5 USD cap. A run
/// the cap stops ends with the result subtype [`OVER_BUDGET`]. The one
/// place a tier's cap is set: the review reserves it while the run runs,
/// and charges it to a run that was charged and left no result.
pub const SPECIALIST_BUDGET_USD: f64 = 0.30;
/// The same for a generalist, or a consultant: real generalist runs
/// cost 0.07 to 0.7, the dearest on the strongest model, so about twice
/// that.
pub const GENERALIST_BUDGET_USD: f64 = 1.50;
/// The least of a pull request's cap that must be left for a
/// generalist, or a consultant, to start: the review then caps the run
/// at what is left in place of its tier's cap. Of 596 generalist runs
/// on record the dearest cost 0.70 and no other more than 0.25, so the
/// dearest with a margin, and half the tier's cap.
pub const GENERALIST_RESERVE_USD: f64 = GENERALIST_BUDGET_USD / 2.0;

/// The most, in US dollars, the one question may spend that asks a
/// generalist to write again the finding lines the review cannot read
/// (ENG-41): it is handed those lines and no pack, so a specialist's cap
/// is ample.
pub const RESTATE_BUDGET_USD: f64 = SPECIALIST_BUDGET_USD;
/// The same for the one question that asks a generalist to weigh the
/// places it skipped (ENG-41): it reads its whole weighing pack again,
/// so it gets a generalist's reserve, which the dearest generalist run on
/// record fits in, and starts only when all of it fits.
pub const SKIPPED_BUDGET_USD: f64 = GENERALIST_RESERVE_USD;

/// The result subtype of a run its `--max-budget-usd` cap stopped.
pub const OVER_BUDGET: &str = "error_max_budget_usd";

/// The cap of one run of an agent of `kind`, in US dollars.
#[must_use]
pub fn budget_of(kind: Kind) -> f64 {
    match kind {
        Kind::Specialist => SPECIALIST_BUDGET_USD,
        Kind::Generalist | Kind::Consultant => GENERALIST_BUDGET_USD,
    }
}

/// The least of a pull request's cap that must be left for a run of an
/// agent of `kind` to start, in US dollars: a specialist's whole cap,
/// and a generalist's reserve.
#[must_use]
pub fn reserve_of(kind: Kind) -> f64 {
    match kind {
        Kind::Specialist => SPECIALIST_BUDGET_USD,
        Kind::Generalist | Kind::Consultant => GENERALIST_RESERVE_USD,
    }
}

/// The cap of one run of an agent of `kind`, as `--max-budget-usd`
/// takes it.
#[must_use]
pub fn budget_usd(kind: Kind) -> String {
    usd(budget_of(kind))
}

/// `cap` US dollars as `--max-budget-usd` takes them.
#[must_use]
pub fn usd(cap: f64) -> String {
    format!("{cap:.2}")
}

/// Caps `command`'s run at `cap` US dollars in place of its tier's
/// cap: what the review holds for it of the pull request's cap.
pub fn cap(command: &mut Command, cap: f64) {
    let mut after = (command.args.iter_mut()).skip_while(|a| *a != BUDGET_FLAG);
    if let Some(value) = after.nth(1) {
        *value = usd(cap);
    }
}

/// Asks `prompt` of `command`'s agent in place of its own prompt.
pub fn ask(command: &mut Command, prompt: String) {
    let mut after = (command.args.iter_mut()).skip_while(|a| *a != "-p");
    if let Some(value) = after.nth(1) {
        *value = prompt;
    }
}

/// The flag a run's cost cap is passed with.
const BUDGET_FLAG: &str = "--max-budget-usd";

/// The prompt `component` gets for `world`: for a specialist or a
/// generalist what the review's run tells it, and for a consultant the
/// target a skill hands it: the tree, the diff and the changed paths.
#[must_use]
pub fn prompt(component: &Component, world: &World) -> String {
    prompt_over(component, world, None)
}

/// What every agent of a review is told of the two trees in its work
/// directory. A path a diff or an agent's instructions name is relative
/// to the repository, and the work directory's own root is main's tree:
/// an agent that reads the path there judges the change against main.
/// The pull request's instruction files (`world::INSTRUCTION_NAMES`) are
/// the one thing `pr-head/` does not hold: an agent that looked for one
/// there found nothing and searched around the work directory, where the
/// run refuses it.
pub const HEAD_TREE: &str = "The pull request's tree is in `pr-head/`: read and search the \
    repository's files there, each as `pr-head/<its path>`, whatever path your diff or your \
    instructions name. The tree around it is main's: it shows only what the change replaced, \
    and nothing the pull request adds. `pr-head/` holds no agent instructions: the pull \
    request's `.claude/` directories and its `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` and \
    `.mcp.json` files are text in `review/pr-instructions.txt`, each file under a \
    `===== <its path> =====` line.";

/// What every agent of a review is told of the line a finding names.
/// The bundle writes the number on each line of the diffs it hands out
/// (`review_bundle::diff::numbered`); the tool an agent reads with
/// numbers the lines of the diff file itself, and one place in ten took
/// that number before the diffs carried their own.
pub const LINE_NUMBERS: &str = "Each line of a diff under `review/` starts with its line \
    number in the pull request's file: a finding's place takes that number, never the \
    number of the line in the diff.";

/// [`prompt`] for a specialist run over `diff`, the work directory's
/// path of its part of a split diff, in place of its own whole one;
/// `diff` is ignored for any other agent.
#[must_use]
pub fn prompt_over(component: &Component, world: &World, diff: Option<&str>) -> String {
    let name = &component.name;
    match component.kind {
        Kind::Specialist => format!(
            "You are `{name}`, a specialist of ParleyInn's review of a pull request \
             (ENG-28). Read only your own diff, `{diff}`, alone \
             first; then `review/context/{name}.md`, which names the review class, \
             your dispatch row and the deterministic findings on your files; never \
             `review/bundle.md`. {HEAD_TREE} {LINE_NUMBERS} Its whole diff against main \
             is `review/pr.diff`. You write no file: state each finding as \
             one line in your text the moment you find it, as your instructions say, \
             and answer with your outcome line alone, `outcome: findings — <sentence>` \
             or `outcome: none — <sentence>`. The review assembles your report from \
             the lines you stated.",
            diff = diff.map_or_else(|| format!("review/diffs/{name}.diff"), str::to_owned)
        ),
        Kind::Generalist => {
            let reports = if world.seeded.is_empty() {
                "none".to_owned()
            } else {
                world
                    .seeded
                    .iter()
                    .map(|r| format!("`{r}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let pack = crate::pack::file_of(name);
            format!(
                "You are `{name}`, a generalist of ParleyInn's review of a pull request \
                 (ENG-28). The review class is {} and the change touches {} ids. Your weighing \
                 pack, `{pack}`, holds the class and the touched ids, your specialists' \
                 reports, {reports}, whole, the hunk at each place they name, where to read \
                 each requirement they cite, and the diff of your specialists' files: read it \
                 whole. Open files of `pr-head/` or `review/pr.diff` only to confirm a place \
                 the pack does not show. {HEAD_TREE} {LINE_NUMBERS} Report as your \
                 instructions say.",
                world.class, world.touched
            )
        }
        Kind::Consultant => format!(
            "You are `{name}`. Review this pull request as your instructions say: its \
             diff against main is `review/pr.diff`, and \
             `review/bundle.md` lists the paths it changes. {HEAD_TREE} {LINE_NUMBERS} \
             You may read files and write none. \
             Answer with your findings and your closing line, nothing else."
        ),
    }
}

/// The command that runs `component` on `world`, on `model` when one is
/// named, logging to `log` and killed after `deadline`.
#[must_use]
pub fn command(
    component: &Component,
    world: &World,
    model: Option<&str>,
    log: &Path,
    deadline: Duration,
) -> Command {
    command_over(component, world, model, log, deadline, None)
}

/// [`command`] for a specialist run over `diff`, its part's diff file
/// in place of its whole one, as [`prompt_over`] says.
#[must_use]
pub fn command_over(
    component: &Component,
    world: &World,
    model: Option<&str>,
    log: &Path,
    deadline: Duration,
    diff: Option<&str>,
) -> Command {
    let mut args: Vec<String> = vec![
        "-p".into(),
        prompt_over(component, world, diff),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
        "--no-session-persistence".into(),
        // No skill listing: a reviewer never runs a skill.
        "--disable-slash-commands".into(),
        "--setting-sources".into(),
        "project".into(),
        "--add-dir".into(),
        PR_HEAD.into(),
    ];
    args.extend(["--max-turns".to_owned(), component.max_turns.to_string()]);
    args.extend(["--allowedTools".to_owned(), TOOLS.to_owned()]);
    args.extend(["--disallowedTools".to_owned(), DISALLOWED.to_owned()]);
    args.extend(["--settings".to_owned(), SETTINGS.to_owned()]);
    args.extend([BUDGET_FLAG.to_owned(), budget_usd(component.kind)]);
    // The command line preloads no skill into a session's agent, so the
    // run is handed their text.
    if let Some(skills) = skill::prompt(&component.skills) {
        args.extend(["--append-system-prompt".to_owned(), skills]);
    }
    match component.kind {
        Kind::Specialist | Kind::Generalist => {
            args.extend(["--agent".to_owned(), component.name.clone()]);
            if let Some(model) = model {
                args.extend(["--model".to_owned(), model.to_owned()]);
            }
        }
        // A consultant's front matter may name no model, so the run
        // always names the one it resolved.
        Kind::Consultant => {
            args.extend([
                "--agent".to_owned(),
                component.name.clone(),
                "--model".to_owned(),
                model.unwrap_or(&component.model).to_owned(),
            ]);
        }
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();

    let mut command = Command::new(PROGRAM, &refs, &world.main)
        .logging_to(log)
        .within(deadline);
    command
        .env
        .push((CACHE_TTL.0.to_owned(), CACHE_TTL.1.to_owned()));
    command
}

/// Runs `command` and reads its log.
///
/// # Errors
///
/// Fails when the command cannot start, or logged nothing readable.
pub fn run(host: &dyn Host, command: &Command) -> Result<RunLog, String> {
    let out = host.run(command)?;
    let path = command
        .stdout_to
        .as_deref()
        .ok_or("the run logs to no file")?;
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut log = log::parse(&text);
    if out.timed_out {
        log.answered = false;
        log.subtype = "deadline".to_owned();
    }

    Ok(log)
}

#[cfg(test)]
mod tests;
