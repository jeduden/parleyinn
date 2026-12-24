//! ENG-28: the review is run by code. `review-run`, given a dispatch,
//! runs each dispatched specialist as its own agent, assembles its
//! report from its run log, runs each dispatched generalist only once
//! its own specialists have ended and the breaker is decided, and
//! writes the review outcome from what they answered, telling each
//! specialist to read only its own diff and the context the review bundle
//! wrote for it, never the whole bundle; that context names the ENG-29
//! record a guarded change lands with and names where to read each
//! requirement its files touch, by path, `offset` and `limit`. The check runs
//! `review-run` on a work directory holding the checkout's definitions
//! of the dispatched agents, with a stand-in for the `claude` command
//! line that records when each agent's run starts and ends, answers as
//! the agent would, and holds two specialists' runs as [`HOLDS`] says:
//! one a generalist does not weigh, until that generalist started, and
//! one it does, briefly, so a generalist that would not wait for it
//! starts first. The review's breaker never trips here, so it holds no
//! generalist back: the breaker has a check of its own.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use review_bundle::cli::{BUNDLE, CONTEXTS, DIFFS};
use review_eval::host::{Command, Host, Output};

use crate::Checkout;

/// The dispatch the check runs: two generalists, three specialists.
pub const DISPATCH: &str =
    r#"{"review-code": ["lang-rust", "test-engineer-unit"], "review-spec": ["lang-markdown"]}"#;

/// The dispatched specialists, sorted.
pub const SPECIALISTS: [&str; 3] = ["lang-markdown", "lang-rust", "test-engineer-unit"];

/// The dispatched generalists, each with the file of the one finding it
/// keeps and the specialist it keeps it from.
pub const GENERALISTS: [(&str, &str, &str); 2] = [
    ("review-code", "src/a.rs", "lang-rust"),
    ("review-spec", "docs/a.md", "lang-markdown"),
];

/// The specialists the stand-in holds, each until the generalist named
/// beside it started or for as long as is named: lang-markdown, which
/// review-code does not weigh, until review-code started, which proves
/// review-code did not wait for it; and lang-rust, which review-code
/// weighs, briefly, so a review-code that did not wait for it would start
/// while it still ran.
pub const HOLDS: [(&str, &str, Duration); 2] = [
    ("lang-markdown", "review-code", Duration::from_secs(10)),
    ("lang-rust", "review-code", Duration::from_secs(2)),
];

/// When an agent's run started or ended, as the stand-in saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Started(String),
    Ended(String),
}

/// What a [`Recorder`] recorded: its events and each run's agent and prompt.
pub type Recorded = (Vec<Event>, Vec<(String, String)>);

/// A stand-in for the `claude` command line: it records each run's
/// start and end and each agent's prompt, and answers as the agent it
/// runs as; when it holds, each run [`HOLDS`] names ends only once its
/// generalist started, or after its time.
#[derive(Debug, Default)]
pub struct Recorder {
    pub events: Mutex<Vec<Event>>,
    /// Each run's agent and the prompt it was given.
    pub prompts: Mutex<Vec<(String, String)>>,
    /// Whether it holds the runs [`HOLDS`] names.
    pub holds: bool,
    started: Mutex<BTreeSet<String>>,
    start: Condvar,
}

impl Recorder {
    /// The events and the prompts it recorded; an error naming the lock
    /// a panicking run poisoned, so a check never reads a list as empty
    /// and passes.
    ///
    /// # Errors
    ///
    /// Fails when a lock of the recorder is poisoned.
    pub fn recorded(self) -> Result<Recorded, String> {
        let events = self
            .events
            .into_inner()
            .map_err(|_| "the stand-in's events lock is poisoned".to_owned())?;
        let prompts = self
            .prompts
            .into_inner()
            .map_err(|_| "the stand-in's prompts lock is poisoned".to_owned())?;
        Ok((events, prompts))
    }

    /// A recorder that holds the runs [`HOLDS`] names.
    #[must_use]
    pub fn holding() -> Self {
        Self {
            holds: true,
            ..Self::default()
        }
    }

    fn record(&self, event: Event) {
        if let Ok(mut events) = self.events.lock() {
            events.push(event);
        }
    }

    /// Notes that `agent` started, waking each run held for it, and
    /// holds `agent`'s run when [`HOLDS`] names it.
    fn hold(&self, agent: &str) {
        if !self.holds {
            return;
        }
        let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
        started.insert(agent.to_owned());
        self.start.notify_all();
        if let Some((_, until, most)) = HOLDS.iter().find(|(held, _, _)| *held == agent) {
            let _ = self
                .start
                .wait_timeout_while(started, *most, |s| !s.contains(*until));
        }
    }
}

impl Host for Recorder {
    fn run(&self, command: &Command) -> Result<Output, String> {
        if let Some(out) = version(command) {
            return Ok(out);
        }
        let agent = agent_of(command);
        if let Ok(mut prompts) = self.prompts.lock() {
            prompts.push((agent.clone(), prompt_of(command)));
        }
        self.record(Event::Started(agent.clone()));
        self.hold(&agent);
        let answered = answer(command, &agent);
        self.record(Event::Ended(agent));
        answered?;

        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    }
}

/// The version line a stand-in `claude --version` prints.
pub const VERSION: &str = "2.1.0 (Claude Code)";

/// What a stand-in answers `command`, when it asks `claude --version`,
/// the one run `review-run` starts that is no agent's.
#[must_use]
pub fn version(command: &Command) -> Option<Output> {
    (command.args == ["--version"]).then(|| Output {
        code: Some(0),
        stdout: format!("{VERSION}\n"),
        ..Output::default()
    })
}

/// The agent `command` runs as.
#[must_use]
pub fn agent_of(command: &Command) -> String {
    command
        .args
        .iter()
        .position(|a| a == "--agent")
        .and_then(|at| command.args.get(at + 1))
        .cloned()
        .unwrap_or_default()
}

/// The prompt `command` gives its agent, the value after `-p`.
#[must_use]
pub fn prompt_of(command: &Command) -> String {
    command
        .args
        .iter()
        .position(|a| a == "-p")
        .and_then(|at| command.args.get(at + 1))
        .cloned()
        .unwrap_or_default()
}

/// What is wrong with what each dispatched specialist among `prompts`
/// was told: not to read its own diff, not to read its own context,
/// or not to leave the bundle unread, which on a large change is too
/// large for one read; and each generalist: not to read its weighing
/// pack, or to read the bundle.
#[must_use]
pub fn prompt_problems(prompts: &[(String, String)]) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, prompt) in prompts {
        if GENERALISTS.iter().any(|(g, _, _)| g == name) {
            problems.extend(pack_problems(name, prompt));
        }
        if !SPECIALISTS.contains(&name.as_str()) {
            continue;
        }
        for own in [
            format!("review/{DIFFS}/{name}.diff"),
            format!("review/{CONTEXTS}/{name}.md"),
        ] {
            if !prompt.contains(&format!("`{own}`")) {
                problems.push(format!("{name} is not told to read {own}"));
            }
        }
        if !prompt.contains(&format!("never `review/{BUNDLE}`")) {
            problems.push(format!(
                "{name} is not told to leave review/{BUNDLE} unread"
            ));
        }
    }

    problems
}

/// What is wrong with what generalist `name` was told in `prompt`: not
/// to read its weighing pack, or to read the bundle, which on a large
/// change is too large to page through.
fn pack_problems(name: &str, prompt: &str) -> Vec<String> {
    let pack = review_eval::pack::file_of(name);
    let mut problems = Vec::new();
    if !prompt.contains(&format!("`{pack}`")) {
        problems.push(format!("{name} is not told to read {pack}"));
    }
    if prompt.contains(&format!("review/{BUNDLE}")) {
        problems.push(format!("{name} is told to read review/{BUNDLE}"));
    }

    problems
}

/// What is wrong with what each part of specialist `name`'s split diff,
/// `count` parts, was told among `prompts`: not to read its own part's
/// diff alone, to read the whole diff, or not to leave the bundle
/// unread; and a part that never ran.
#[must_use]
pub fn part_problems(name: &str, count: usize, prompts: &[(String, String)]) -> Vec<String> {
    let mine: Vec<&str> = prompts
        .iter()
        .filter(|(agent, _)| agent == name)
        .map(|(_, prompt)| prompt.as_str())
        .collect();
    let mut problems = Vec::new();
    let whole = format!("Read only your own diff, `review/{DIFFS}/{name}.diff`");
    for index in 1..=count {
        let own = format!("Read only your own diff, `review/{DIFFS}/{name}.{index}.diff`");
        if !mine.iter().any(|p| p.contains(&own)) {
            problems.push(format!(
                "{name} part {index} is not told to read its own part's diff review/{DIFFS}/{name}.{index}.diff"
            ));
        }
    }
    for prompt in &mine {
        if prompt.contains(&whole) {
            problems.push(format!("{name} is told to read the whole diff in a part"));
        }
        if !prompt.contains(&format!("never `review/{BUNDLE}`")) {
            problems.push(format!(
                "{name} is not told to leave review/{BUNDLE} unread in a part"
            ));
        }
    }

    problems
}

/// The finding a stand-in specialist states in its text.
pub const FINDING: &str = "src/a.rs:1 — if not addressed: a long line hides a bug — I9";

/// The lines one `Read` of the agent's file tool takes unless told
/// otherwise.
pub const CHUNK: usize = review_eval::coverage::DEFAULT_LIMIT;

/// The diff file `command`'s prompt tells its specialist to read, its
/// part's when it runs in parts; none when it names none.
#[must_use]
pub fn diff_of(command: &Command) -> Option<String> {
    let prompt = prompt_of(command);
    let rest = prompt.split("Read only your own diff, `").nth(1)?;
    rest.split('`').next().map(str::to_owned)
}

/// The stream-json lines of a main-thread `Read` of `path`, `limit`
/// lines from line `offset`, in the model call `id`, and the tool's
/// result, as the `claude` command line logs them.
#[must_use]
pub fn read_lines(id: &str, path: &str, (offset, limit): (usize, usize)) -> String {
    let tool = format!("{id}-read-{offset}");
    let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": id, "model": "claude-haiku-5-5", "usage": {},
        "content": [{"type": "tool_use", "id": tool, "name": "Read",
                     "input": {"file_path": path, "offset": offset, "limit": limit}}]}});
    let result = serde_json::json!({"type": "user", "parent_tool_use_id": null, "message": {
        "content": [{"type": "tool_result", "tool_use_id": tool,
                     "content": format!("lines {offset} to {} of {path}", offset + limit - 1)}]}});
    format!("{call}\n{result}\n")
}

/// The reads, in the model call `id`, of the whole diff `command`'s
/// prompt names, in chunks of [`CHUNK`] lines from its first, as
/// [`read_lines`] logs them; none when it names none.
#[must_use]
pub fn reads_of(command: &Command, id: &str) -> String {
    let Some(rel) = diff_of(command) else {
        return String::new();
    };
    let path = command.cwd.join(&rel);
    let lines = fs::read_to_string(&path).map_or(0, |t| t.lines().count());
    let path = path.display().to_string();
    (0..lines.max(1).div_ceil(CHUNK))
        .map(|at| read_lines(id, &path, (at * CHUNK + 1, CHUNK)))
        .collect()
}

/// Answers `command` as `agent` would, in its log alone: a specialist
/// reads its whole diff, states one linked finding in its text and
/// answers its outcome line; a generalist keeps, as a nit, the finding
/// of the specialist [`GENERALISTS`] names for it.
fn answer(command: &Command, agent: &str) -> Result<(), String> {
    let (text, result) = if let Some((_, path, from)) =
        GENERALISTS.iter().find(|(g, _, _)| *g == agent)
    {
        // It also weighs the stand-in specialists' finding, so no
        // finding of theirs is left unweighed, in its own name, so the
        // drop leaves the finding it keeps there from `from` standing.
        let answer = format!(
            "{path}:1 — nit — a long line — {from}\ndropped — src/a.rs:1 — weighed above — {agent}\n\
                 {agent} finds its scope sound."
        );
        (answer.clone(), answer)
    } else {
        return stated(command, agent, &reads_of(command, &format!("m-{agent}")));
    };
    write_log(command, &format!("m-{agent}"), (&text, &result), "")
}

/// Writes the log of specialist `agent`'s run of `command`: after
/// `reads`, one linked finding stated in its text, then its outcome
/// line as its answer.
///
/// # Errors
///
/// Fails when the run logs to no file, or naming the log that cannot be
/// written.
pub(crate) fn stated(command: &Command, agent: &str, reads: &str) -> Result<(), String> {
    let text = format!("I read the diff.\n{FINDING}");
    let result = format!("outcome: findings — {agent} saw one finding.");
    write_log(command, &format!("m-{agent}"), (&text, &result), reads)
}

/// Writes `command`'s log: after `reads`, the model call `id` stating
/// `text`, then a successful result answering `result`.
fn write_log(
    command: &Command,
    id: &str,
    (text, result): (&str, &str),
    reads: &str,
) -> Result<(), String> {
    let log = command
        .stdout_to
        .as_deref()
        .ok_or("the run logs to no file")?;
    let call = serde_json::json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": id, "model": "claude-haiku-5-5", "usage": {},
        "content": [{"type": "text", "text": text}]}});
    let line = serde_json::json!({"type": "result", "subtype": "success", "is_error": false,
        "result": result, "total_cost_usd": 0.01, "num_turns": 2});
    fs::write(log, format!("{reads}{call}\n{line}\n"))
        .map_err(|e| format!("write {}: {e}", log.display()))
}

/// Lays out in `workdir` what the review job prepares for `review-run`,
/// as [`lay_out`] does, and an empty diff for each specialist, which the
/// bundle writes every one and each is told to read.
///
/// # Errors
///
/// Fails naming the file that cannot be read or written.
pub fn prepare(checkout: &Checkout, workdir: &Path) -> Result<(), String> {
    lay_out(checkout, workdir)?;
    let dir = workdir.join("review").join(DIFFS);
    fs::create_dir_all(&dir).map_err(|e| format!("make {}: {e}", dir.display()))?;
    for name in SPECIALISTS {
        let path = dir.join(format!("{name}.diff"));
        fs::write(&path, "").map_err(|e| format!("write {}: {e}", path.display()))?;
    }

    Ok(())
}

/// Lays out in `workdir` what the review job prepares for `review-run`
/// but the diffs: the dispatch, the bundle's printed output and the
/// checkout's definitions of every dispatched agent.
///
/// # Errors
///
/// Fails naming the file that cannot be read or written.
pub fn lay_out(checkout: &Checkout, workdir: &Path) -> Result<(), String> {
    let write = |dir: &str, file: &str, text: &str| {
        let dir = workdir.join(dir);
        fs::create_dir_all(&dir).map_err(|e| format!("make {}: {e}", dir.display()))?;
        let path = dir.join(file);
        fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))
    };
    write("review", "dispatch.json", DISPATCH)?;
    write(
        "",
        "class.txt",
        "class=standard\ntouched=1\nfindings=0\nconsults=5\n",
    )?;
    let names = SPECIALISTS
        .iter()
        .chain(GENERALISTS.iter().map(|(g, _, _)| g));
    for name in names {
        let file = format!("{name}.md");
        let text = checkout.read(&format!(".claude/agents/{file}"))?;
        write(".claude/agents", &file, &text)?;
        lay_out_skills(checkout, &text, workdir)?;
    }
    Ok(())
}

/// Lays out in `workdir` the checkout's skills that the agent file
/// `text` names in its front matter, which the run of that agent loads
/// with it.
///
/// # Errors
///
/// Fails naming the file that cannot be read or written.
pub fn lay_out_skills(checkout: &Checkout, text: &str, workdir: &Path) -> Result<(), String> {
    let names = adr::front_matter(text)
        .ok()
        .and_then(|(fields, _)| fields.get("skills").map(|v| review_eval::skill::listed(v)))
        .unwrap_or_default();
    for name in names {
        for (rel, bytes) in review_eval::skill::files(&checkout.root, &name)? {
            let path = workdir.join(&rel);
            let dir = path.parent().unwrap_or(workdir);
            fs::create_dir_all(dir).map_err(|e| format!("make {}: {e}", dir.display()))?;
            fs::write(&path, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
        }
    }

    Ok(())
}

/// What is wrong with the order of `events`: a dispatched agent that did
/// not run exactly once, an agent run that was not dispatched, a
/// generalist that started before one of its own specialists ended, and
/// a generalist waiting for the specialist [`HOLDS`] first names, which
/// it does not weigh.
#[must_use]
pub fn order_problems(events: &[Event]) -> Vec<String> {
    order_problems_by(events, DISPATCH)
}

/// [`order_problems`] by the dispatch text `dispatch`.
fn order_problems_by(events: &[Event], dispatch: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let generalists: Vec<&str> = GENERALISTS.iter().map(|(g, _, _)| *g).collect();
    let at = |want: Event| -> Vec<usize> {
        events
            .iter()
            .enumerate()
            .filter(|(_, e)| **e == want)
            .map(|(i, _)| i)
            .collect()
    };
    let started = |name: &str| at(Event::Started(name.to_owned()));
    for name in SPECIALISTS.iter().chain(&generalists) {
        let runs = started(name).len();
        if runs != 1 {
            problems.push(format!(
                "{name} ran {runs} times, not once as its own agent"
            ));
        }
    }
    for event in events {
        if let Event::Started(name) = event
            && !SPECIALISTS.contains(&name.as_str())
            && !generalists.contains(&name.as_str())
        {
            problems.push(format!("{name} ran but was not dispatched"));
        }
    }
    let dispatch = match parse_dispatch(dispatch) {
        Ok(dispatch) => dispatch,
        Err(problem) => {
            problems.push(problem);
            return problems;
        }
    };
    for generalist in &generalists {
        let Some(&start) = started(generalist).first() else {
            continue;
        };
        for specialist in dispatch.get(*generalist).into_iter().flatten() {
            if at(Event::Ended(specialist.clone()))
                .iter()
                .any(|&end| end > start)
            {
                problems.push(format!(
                    "{generalist} started before its specialist {specialist} ended"
                ));
            }
        }
    }
    let (held, until, _) = HOLDS[0];
    let ended = at(Event::Ended(held.to_owned()));
    if let (Some(&start), Some(&end)) = (started(until).first(), ended.first())
        && start > end
    {
        problems.push(format!(
            "{until} did not start while {held}, a specialist it does not weigh, still ran"
        ));
    }

    problems
}

/// What is wrong with the files `review-run` wrote in `workdir`: an
/// outcome that does not read, a finding a generalist answered that it
/// leaves out, an agent that answered but is not consulted, and a
/// specialist's report not assembled from its log: the finding it
/// stated, then the outcome line it answered, nothing else.
#[must_use]
pub fn outcome_problems(workdir: &Path) -> Vec<String> {
    let read = |rel: &str| {
        let path = workdir.join(rel);
        fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))
    };
    let mut problems = Vec::new();
    for name in SPECIALISTS {
        let want = format!("{FINDING}\noutcome: findings — {name} saw one finding.\n");
        match read(&format!("review/reports/{name}.md")) {
            Ok(report) if report == want => {}
            Ok(report) => problems.push(format!(
                "{name}'s report is not assembled from its log: {report:?}"
            )),
            Err(e) => problems.push(e),
        }
    }
    match read("review/outcome.json").and_then(|text| {
        review_gate::parse_outcome(&text).map_err(|e| format!("review/outcome.json: {e}"))
    }) {
        Ok(outcome) => {
            for (generalist, path, _) in GENERALISTS {
                if !outcome.findings.iter().any(|f| f.path == path) {
                    problems.push(format!(
                        "the review outcome leaves out the finding on {path} {generalist} answered"
                    ));
                }
            }
        }
        Err(e) => problems.push(e),
    }
    match read("review/consulted.json").and_then(|text| {
        serde_json::from_str::<Vec<String>>(&text)
            .map_err(|e| format!("review/consulted.json: {e}"))
    }) {
        Ok(consulted) => {
            let names = SPECIALISTS
                .iter()
                .chain(GENERALISTS.iter().map(|(g, _, _)| g));
            for name in names {
                if !consulted.iter().any(|c| c == name) {
                    problems.push(format!("{name} answered but is not consulted"));
                }
            }
        }
        Err(e) => problems.push(e),
    }

    problems
}

/// Runs `review-run` on the work directory `workdir`, prepared from
/// `checkout`, with the [`Recorder`] standing in for the `claude`
/// command line, and returns what is wrong with what it ran and wrote.
#[must_use]
pub fn review_runs_by_code(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    if let Err(e) = prepare(checkout, workdir) {
        return vec![e];
    }
    let host = Recorder::holding();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = [
        "--workdir".to_owned(),
        workdir.display().to_string(),
        "--breaker-fraction=1".to_owned(),
    ];
    let code = review_run::cli::run(&host, args, &mut out, &mut err);
    if code != review_run::cli::EXIT_OK {
        let err = String::from_utf8_lossy(&err);
        let why = err.lines().last().unwrap_or_default();
        return vec![format!("review-run exited {code}: {why}")];
    }
    let mut problems = with_recorded(host, |events, prompts| {
        let mut problems = order_problems(&events);
        problems.extend(prompt_problems(&prompts));
        problems
    });
    problems.extend(outcome_problems(workdir));
    problems.extend(split_runs_by_code(checkout, &workdir.join("split")));
    problems.extend(context_problems(checkout, &workdir.join("bundle")));
    problems.extend(record_problems(checkout, &workdir.join("record")));

    problems
}

#[cfg(test)]
mod tests;

/// The dispatch the host was given, or why it does not parse.
fn parse_dispatch(raw: &str) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    serde_json::from_str(raw)
        .map_err(|e| format!("the dispatch the host was given does not parse: {e}"))
}

/// The specialist whose diff the split check makes too large for one
/// run, and the files its two parts hold.
pub const SPLIT: (&str, [&str; 2]) = ("lang-rust", ["src/a.rs", "src/b.rs"]);

/// A diff of `path` too large with another for one run.
fn section(path: &str) -> String {
    let body = "+let x = 1;\n".repeat(2500);
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -0,0 +1,2500 @@\n{body}")
}

/// Runs `review-run` on a work directory `workdir` prepared from
/// `checkout` whose specialist [`SPLIT`] names has a diff too large for
/// one run, and returns what is wrong with what each of its parts was
/// told.
#[must_use]
pub fn split_runs_by_code(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    if let Err(e) = lay_out(checkout, workdir) {
        return vec![e];
    }
    let (name, files) = SPLIT;
    let dir = workdir.join("review").join(DIFFS);
    let diff: String = files.iter().map(|f| section(f)).collect();
    let written =
        fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join(format!("{name}.diff")), diff));
    if let Err(e) = written {
        return vec![format!("write {}: {e}", dir.display())];
    }
    let host = Recorder::default();
    let args = [
        "--workdir".to_owned(),
        workdir.display().to_string(),
        "--breaker-fraction=1".to_owned(),
    ];
    let code = review_run::cli::run(&host, args, &mut Vec::new(), &mut Vec::new());
    if code != review_run::cli::EXIT_OK {
        return vec![format!("review-run exited {code} on a split diff")];
    }

    with_recorded(host, |_, prompts| {
        part_problems(name, files.len(), &prompts)
    })
}

/// What `check` finds in what `host` recorded; the poisoned lock, when
/// one is, as the only problem.
fn with_recorded(
    host: Recorder,
    check: impl FnOnce(Vec<Event>, Vec<(String, String)>) -> Vec<String>,
) -> Vec<String> {
    match host.recorded() {
        Ok((events, prompts)) => check(events, prompts),
        Err(e) => vec![e],
    }
}

/// The specialist whose context the context check reads, the file the
/// change edits, and the requirement it names. No stakeholder path
/// holds the file: a finding that turns on the stakeholder's consent is
/// in no context ([`crate::review_consent`]).
pub const CONTEXT: (&str, &str, &str) = ("lang-markdown", "docs/testing.md", "ENG-28");

/// What the change of the context check adds after the id: a line that
/// lifts a ban, so the bundle has a finding on the file to put in the
/// context.
const LIFTS_A_BAN: &str = "allows clippy::disallowed_methods";

/// What is wrong with the context specialist [`CONTEXT`] names that the
/// review bundle wrote, run on `checkout` as both trees with a change
/// to the file [`CONTEXT`] names, into `out`: it lacks the review class,
/// the touched ids, a dispatch row that names the specialist, a
/// deterministic finding on its files, or names the requirement its file
/// names other than by where to read it.
#[must_use]
pub fn context_problems(checkout: &Checkout, out: &Path) -> Vec<String> {
    let (_, path, id) = CONTEXT;
    let diff = format!("{}+{id} {LIFTS_A_BAN}\n", one_line_diff(path));
    match bundle(checkout, out, &diff, "[]") {
        Ok(printed) => {
            let mut problems = context_in(out, &printed);
            problems.extend(quoted_in(out, checkout.requirement(id)));
            problems
        }
        Err(problems) => problems,
    }
}

/// What is wrong with how the context [`CONTEXT`] names, among the files
/// the review bundle wrote into `out`, names `row`, the requirement its
/// file names, by where to read it; a context it did not write, or a row that did not read,
/// is named.
#[must_use]
pub fn quoted_in(out: &Path, row: Result<srs::Requirement, String>) -> Vec<String> {
    let name = CONTEXT.0;
    let file = out.join(format!("{CONTEXTS}/{name}.md"));
    match (row, fs::read_to_string(&file)) {
        (Ok(row), Ok(context)) => row_lacks(name, &row, &context),
        (Err(e), _) => vec![e],
        (Ok(_), Err(e)) => vec![format!("read {}: {e}", file.display())],
    }
}

/// What `context`, the context for `name`, lacks of `row`, the
/// requirement its file names: its path, `offset` and `limit` in the
/// specification, or what it holds beside them, its text, word for word.
#[must_use]
pub fn row_lacks(name: &str, row: &srs::Requirement, context: &str) -> Vec<String> {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let file = row.path.file_name().unwrap_or_default().to_string_lossy();
    let path = format!("docs/srs/{file}");
    let place = format!("{path}, offset {}, limit {}", row.line, row.lines);
    let (head, tail) = (
        format!("- `{}`, ", row.id),
        format!("`{path}`, offset {}, limit {}", row.line, row.lines),
    );
    let mut problems = Vec::new();
    let named = (context.lines()).any(|l| l.starts_with(&head) && l.ends_with(&tail));
    if !named {
        problems.push(format!(
            "the context for {name} does not name {} at {place}",
            row.id
        ));
    }
    let quoted: Vec<&str> = (context.lines())
        .filter_map(|l| l.strip_prefix("> "))
        .collect();
    if words(&quoted.join(" ")).contains(&words(&row.text)) {
        problems.push(format!(
            "the context for {name} quotes {} it should only name",
            row.id
        ));
    }

    problems
}

/// The head of a diff of `path` that adds one line, which follows.
pub(crate) fn one_line_diff(path: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n")
}

/// Runs the review bundle on `checkout` as both trees, with `diff` as
/// the change and `consent` as the stakeholder's comments, into `out`,
/// and returns its step outputs, or why it did not run.
pub(crate) fn bundle(
    checkout: &Checkout,
    out: &Path,
    diff: &str,
    consent: &str,
) -> Result<String, Vec<String>> {
    let files = out.join("in");
    fs::create_dir_all(&files)
        .and_then(|()| fs::write(files.join("pr.diff"), diff))
        .and_then(|()| fs::write(files.join("consent.json"), consent))
        .map_err(|e| vec![format!("write {}: {e}", files.display())])?;
    let args = [
        "--base".to_owned(),
        checkout.root.display().to_string(),
        "--head".to_owned(),
        checkout.root.display().to_string(),
        "--diff".to_owned(),
        files.join("pr.diff").display().to_string(),
        "--out".to_owned(),
        out.display().to_string(),
        "--consent".to_owned(),
        files.join("consent.json").display().to_string(),
    ];
    let mut printed = Vec::new();
    let mut err = Vec::new();
    let code = review_bundle::cli::run(args, &mut printed, &mut err);
    if code != review_bundle::cli::EXIT_OK {
        let err = String::from_utf8_lossy(&err);
        return Err(vec![format!(
            "review-bundle exited {code}: {}",
            err.lines().last().unwrap_or_default()
        )]);
    }
    Ok(String::from_utf8_lossy(&printed).into_owned())
}

/// The accepted decision record the record check changes beside the
/// invariants: one that names ENG-29 and the invariants, so it is the
/// record ENG-29 asks such a change for.
pub const RECORD: &str = "docs/adr/ADR-2610260751-invariants-one-section-each.md";

/// The file of the invariants, which the record check changes.
pub(crate) const INVARIANTS: &str = "docs/srs/invariants.md";

/// A stakeholder comment that consents, as the record check hands it
/// to the bundle.
const CONSENT: &str =
    r#"[{"author": "stakeholder", "at": "2026-01-01T00:00:00Z", "body": "I consent."}]"#;

/// What is wrong with the context of the specialist [`CONTEXT`] names
/// that the review bundle wrote, run on `checkout` as both trees with a
/// change to the invariants, to [`RECORD`] and a consenting comment,
/// into `out`: it does not name the ENG-29 record the change lands
/// with.
#[must_use]
pub fn record_problems(checkout: &Checkout, out: &Path) -> Vec<String> {
    record_problems_of(out, |diff| bundle(checkout, out, diff, CONSENT))
}

/// [`record_problems`] of the files `bundle` wrote into `out` when
/// handed the diff of the change: its problems when it did not run.
fn record_problems_of(
    out: &Path,
    bundle: impl FnOnce(&str) -> Result<String, Vec<String>>,
) -> Vec<String> {
    let diff: String = [INVARIANTS, RECORD]
        .iter()
        .map(|path| format!("{}+x\n", one_line_diff(path)))
        .collect();
    match bundle(&diff) {
        Ok(_) => record_in(out),
        Err(problems) => problems,
    }
}

/// What is wrong with the context [`CONTEXT`] names among the files the
/// review bundle wrote into `out` for a change that lands with
/// [`RECORD`]; a context it did not write is named.
#[must_use]
pub fn record_in(out: &Path) -> Vec<String> {
    let name = CONTEXT.0;
    let file = out.join(format!("{CONTEXTS}/{name}.md"));
    match fs::read_to_string(&file) {
        Ok(context) => record_lacks(name, &context),
        Err(e) => vec![format!("read {}: {e}", file.display())],
    }
}

/// What `context`, the context for `name`, lacks of the ENG-29 record
/// [`RECORD`]: its section or the record's path.
#[must_use]
pub fn record_lacks(name: &str, context: &str) -> Vec<String> {
    if context.contains("## ENG-29 record") && context.contains(&format!("`{RECORD}`")) {
        Vec::new()
    } else {
        vec![format!(
            "the context for {name} lacks the ENG-29 record {RECORD}"
        )]
    }
}

/// What is wrong with the context [`CONTEXT`] names among the files the
/// review bundle wrote into `out`, `printed` its step outputs; a file
/// it did not write is named.
#[must_use]
pub fn context_in(out: &Path, printed: &str) -> Vec<String> {
    let (name, path, id) = CONTEXT;
    let read = |rel: &str| {
        let file = out.join(rel);
        fs::read_to_string(&file).map_err(|e| format!("read {}: {e}", file.display()))
    };
    match (
        read(review_bundle::cli::DISPATCH),
        read(review_bundle::cli::CHECKED),
        read(&format!("{CONTEXTS}/{name}.md")),
    ) {
        (Ok(dispatch), Ok(checked), Ok(context)) => {
            context_lacks(name, path, id, printed, &dispatch, &checked, &context)
        }
        (d, c, x) => [d, c, x].into_iter().filter_map(Result::err).collect(),
    }
}

/// What `context`, the context for `name` the review bundle wrote for a
/// change to `path` naming `id`, lacks of what the bundle's other
/// outputs say: `printed` its step outputs, `dispatch` and `checked`
/// its files.
#[must_use]
pub fn context_lacks(
    name: &str,
    path: &str,
    id: &str,
    printed: &str,
    dispatch: &str,
    checked: &str,
    context: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let output = |key: &str| {
        printed
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or_default()
    };
    let class = output("class");
    if class.is_empty() || !context.contains(&format!("Class: **{class}**")) {
        problems.push(format!(
            "the context for {name} lacks the review class {class:?}"
        ));
    }
    if output("touched") != "1" || !context.contains(&format!("touches 1 id: {id}")) {
        problems.push(format!("the context for {name} lacks the touched id {id}"));
    }
    let rows: Vec<(String, Vec<String>)> =
        serde_json::from_str::<std::collections::BTreeMap<String, Vec<String>>>(dispatch)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, specialists)| specialists.iter().any(|s| s == name))
            .collect();
    if rows.is_empty() {
        problems.push(format!("the dispatch has no row naming {name}"));
    }
    for (generalist, _) in rows {
        if !context.contains(&format!("- `{generalist}`, weighing")) {
            problems.push(format!(
                "the context for {name} lacks its dispatch row under {generalist}"
            ));
        }
    }
    let findings = serde_json::from_str::<Vec<serde_json::Value>>(checked).unwrap_or_default();
    let on_path: Vec<_> = findings
        .iter()
        .filter(|f| f["path"].as_str() == Some(path))
        .collect();
    if on_path.is_empty() {
        problems.push(format!(
            "the bundle found nothing on {path} to put in the context"
        ));
    }
    for f in on_path {
        let line = f["line"].as_u64().unwrap_or_default();
        if !context.contains(&format!("`{path}:{line}`")) {
            problems.push(format!(
                "the context for {name} lacks the deterministic finding on {path}:{line}"
            ));
        }
    }

    problems
}
