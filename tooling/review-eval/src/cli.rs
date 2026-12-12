//! The `review-eval` command line: `check` runs the deterministic
//! check of the cases; `plan` names the components a pull request
//! changed; `run` evaluates components on their model, or on one the
//! run names, and writes the scorecard, the findings the review gate
//! weighs and the report; `compare` reads a scorecard against the
//! published one; `publish` writes a scorecard's lines into it.
//! `stage-credential` writes the Claude token it is handed into
//! a credentials file no agent reads, and `scrub` replaces every form
//! of that token in the files a job keeps, failing closed when it found
//! one (ENG-28). `override-model` rewrites the model one agent runs on in
//! a tree, for the stability measurement's comparison of one agent on two
//! models (ENG-32).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::case::Case;
use crate::component::{self, Component, Kind, file_of, hash, suite_of};
use crate::credential::{self, Confined, TOKEN_VAR};
use crate::host::Host;
use crate::log::RunLog;
use crate::plan::{self, Planned};
use crate::score::{CaseRecord, RunRecord, Scorecard, SuiteRecord, decided};
use crate::secret::{self, Scrubber};
use crate::{
    CASES, DEADLINE_SECONDS, check, compare, grade, override_model, published, report,
    requirements, runner, world,
};

/// Every case passed, or the command had nothing to fail on.
pub const EXIT_OK: u8 = 0;
/// A case failed, the check found a problem, or a file could not be
/// read or written.
pub const EXIT_FAILURE: u8 = 1;
/// The command line is wrong.
pub const EXIT_USAGE: u8 = 2;
/// An agent's output held the Claude token: every form of it found was
/// replaced, and the job fails closed (ENG-28).
pub const EXIT_LEAKED: u8 = 3;

/// How to call it.
pub const USAGE: &str = "usage: review-eval check [--checkout DIR] [--tree DIR] [--cases DIR]
       review-eval plan --base DIR --head DIR [--consent FILE] [--out FILE]
       review-eval run --out DIR (--component NAME)... | --all | --plan FILE
                       [--checkout DIR] [--tree DIR] [--cases DIR] [--base-cases DIR]
                       [--model MODEL] [--credential DIR]
                       [--repetitions N] [--passes K] [--parallel P] [--deadline SECONDS]
       review-eval stage-credential --dir DIR
       review-eval scrub [--credential DIR] (--path PATH)...
       review-eval override-model --tree DIR --override AGENT=MODEL
       review-eval compare --published FILE --scorecard FILE
       review-eval publish --scorecard FILE --into FILE";

/// The files a run writes under its `--out` directory.
pub const SCORECARD_JSON: &str = "scorecard.json";
pub const SCORECARD_TEXT: &str = "scorecard.txt";
pub const FINDINGS_JSON: &str = "findings.json";
pub const REPORT_MD: &str = "report.md";
/// Where a run keeps each run's log, report and grade.
pub const RUNS: &str = "runs";

/// How many cases run at once unless the run says otherwise.
const PARALLEL: usize = 12;

/// What `run` evaluates with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The checkout the worlds are worktrees of.
    pub checkout: PathBuf,
    /// The tree the components are read from.
    pub tree: PathBuf,
    /// The written cases.
    pub cases: PathBuf,
    /// Written cases that judge a component instead of `cases`'s when
    /// they hold a directory for it: main's, in the review of a pull
    /// request, but for the case files the stakeholder consented to.
    pub base_cases: Option<check::Base>,
    /// A model every component runs on instead of its own.
    pub model: Option<String>,
    /// Repetitions and passes in place of each case's own.
    pub repetitions: Option<usize>,
    pub passes: Option<usize>,
    pub parallel: usize,
    pub deadline: Duration,
    pub out: PathBuf,
}

/// Runs `args` and returns the exit code; `main` without the process.
pub fn run(
    host: &dyn Host,
    args: impl IntoIterator<Item = String>,
    stdout: &mut dyn Write,
    stderr: &mut (dyn Write + Send),
) -> u8 {
    run_with(host, args, None, stdout, stderr)
}

/// [`run`], handed `token`, the Claude token the process holds
/// in [`TOKEN_VAR`], when it holds one: what `stage-credential` stages,
/// and a form `scrub` and `run` replace.
pub fn run_with(
    host: &dyn Host,
    args: impl IntoIterator<Item = String>,
    token: Option<&str>,
    stdout: &mut dyn Write,
    stderr: &mut (dyn Write + Send),
) -> u8 {
    let (command, flags) = match parse(args) {
        Ok(parsed) => parsed,
        Err(e) => {
            let _ = writeln!(stderr, "review-eval: {e}\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let result = match command.as_str() {
        "check" => check_command(&flags, stdout),
        "plan" => plan_command(&flags, stdout),
        "run" => run_command(host, &flags, token, stdout, stderr),
        "stage-credential" => stage_command(&flags, token, stdout),
        "scrub" => scrub_command(&flags, token, stdout),
        "override-model" => override_command(&flags, stdout),
        "compare" => compare_command(&flags, stdout),
        "publish" => publish_command(&flags, stdout),
        other => Err(Usage(format!("no command {other}"))),
    };
    match result {
        Ok(code) => code,
        Err(Usage(e)) => {
            let _ = writeln!(stderr, "review-eval: {e}\n{USAGE}");
            EXIT_USAGE
        }
        Err(Failed(e)) => {
            let _ = writeln!(stderr, "review-eval: {e}");
            EXIT_FAILURE
        }
        Err(Leaked(n)) => {
            let _ = writeln!(stderr, "review-eval: {}", leaked(n));
            EXIT_LEAKED
        }
    }
}

/// What a job that found the Claude token in an agent's output says.
#[must_use]
pub fn leaked(n: usize) -> String {
    format!("an agent's output contained the Claude token: {n} redacted; revoke and rotate it")
}

/// Why a command did not run to its end.
enum Problem {
    Usage(String),
    Failed(String),
    /// The Claude token was found this many times, and replaced.
    Leaked(usize),
}

use Problem::{Failed, Leaked, Usage};

impl From<String> for Problem {
    fn from(e: String) -> Self {
        Failed(e)
    }
}

/// The flags a command got, each with its values in order; a flag
/// without a value holds an empty string.
type Flags = BTreeMap<String, Vec<String>>;

/// The command and its flags, from `args`.
fn parse(args: impl IntoIterator<Item = String>) -> Result<(String, Flags), String> {
    let mut args = args.into_iter().peekable();
    let command = args.next().ok_or("no command")?;
    let mut flags = Flags::new();
    while let Some(arg) = args.next() {
        let Some(flag) = arg.strip_prefix("--") else {
            return Err(format!("unexpected argument {arg:?}"));
        };
        let (name, value) = match flag.split_once('=') {
            Some((name, value)) => (name.to_owned(), value.to_owned()),
            None => {
                let value = match args.peek() {
                    Some(next) if !next.starts_with("--") => args.next().unwrap_or_default(),
                    _ => String::new(),
                };
                (flag.to_owned(), value)
            }
        };
        flags.entry(name).or_default().push(value);
    }

    Ok((command, flags))
}

/// The one value of `flag`, when given.
fn one(flags: &Flags, flag: &str) -> Result<Option<String>, Problem> {
    match flags.get(flag).map(Vec::as_slice) {
        None => Ok(None),
        Some([value]) if !value.is_empty() => Ok(Some(value.clone())),
        Some([_]) => Err(Usage(format!("--{flag} needs a value"))),
        Some(_) => Err(Usage(format!("--{flag} given more than once"))),
    }
}

/// The one value of `flag`, which must be given.
fn required(flags: &Flags, flag: &str) -> Result<String, Problem> {
    one(flags, flag)?.ok_or_else(|| Usage(format!("--{flag} is required")))
}

/// Refuses a flag the command does not take.
fn only(flags: &Flags, allowed: &[&str]) -> Result<(), Problem> {
    match flags.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(flag) => Err(Usage(format!("unknown flag --{flag}"))),
        None => Ok(()),
    }
}

/// A number `flag` names.
fn number(flags: &Flags, flag: &str) -> Result<Option<usize>, Problem> {
    one(flags, flag)?
        .map(|v| {
            v.parse()
                .map_err(|_| Usage(format!("--{flag} {v} is not a number")))
        })
        .transpose()
}

/// The checkout, the tree and the cases directory a command reads.
fn places(flags: &Flags) -> Result<(PathBuf, PathBuf, PathBuf), Problem> {
    let checkout = PathBuf::from(one(flags, "checkout")?.unwrap_or_else(|| ".".to_owned()));
    let tree = one(flags, "tree")?.map_or_else(|| checkout.clone(), PathBuf::from);
    let cases = one(flags, "cases")?.map_or_else(|| checkout.join(CASES), PathBuf::from);

    Ok((checkout, tree, cases))
}

fn check_command(flags: &Flags, stdout: &mut dyn Write) -> Result<u8, Problem> {
    only(flags, &["checkout", "tree", "cases"])?;
    let (checkout, tree, cases) = places(flags)?;
    let problems = check::problems(&checkout, &tree, &cases, None);
    if problems.is_empty() {
        let cases = check::all_cases(&checkout, &cases)?;
        let components = component::names(&checkout)?;
        let _ = writeln!(
            stdout,
            "every case applies and every component has its cases: {} cases, {} components",
            cases.len(),
            components.len()
        );
        return Ok(EXIT_OK);
    }
    for problem in &problems {
        let _ = writeln!(stdout, "{problem}");
    }

    Ok(EXIT_FAILURE)
}

fn plan_command(flags: &Flags, stdout: &mut dyn Write) -> Result<u8, Problem> {
    only(flags, &["base", "head", "out", "consent"])?;
    let base = required(flags, "base")?;
    let head = required(flags, "head")?;
    let mut planned = plan::between(Path::new(&base), Path::new(&head))?;
    // The stakeholder's comments, as the review collects them: a case
    // file one of them names judges as the pull request has it (ENG-21).
    if let Some(file) = one(flags, "consent")? {
        let unread = |e: String| format!("read {file}: {e}");
        let json = fs::read_to_string(&file).map_err(|e| unread(e.to_string()))?;
        let consents = review_bundle::cli::consents(&json).map_err(unread)?;
        planned = plan::consented(Path::new(&base), Path::new(&head), planned, &consents)?;
    }
    if let Some(out) = one(flags, "out")? {
        let text = serde_json::to_string_pretty(&planned).map_err(|e| e.to_string())?;
        fs::write(&out, format!("{text}\n")).map_err(|e| format!("write {out}: {e}"))?;
    }
    if planned.is_empty() {
        let _ = writeln!(stdout, "nothing to evaluate: no component or case changed");
    }
    for p in &planned {
        let _ = writeln!(stdout, "{}: {}", p.component, p.reason);
        for line in p.judged() {
            let _ = writeln!(stdout, "  {line}");
        }
    }
    if !planned.is_empty() {
        let names: Vec<String> = planned.iter().map(|p| p.component.clone()).collect();
        let _ = writeln!(stdout, "{}", estimate_line(Path::new(&head), &names));
    }

    Ok(EXIT_OK)
}

/// What evaluating `components` of the tree `head` is expected to take
/// at the run's own bound, so a plan too big to wait for shows before the
/// evaluation starts; cases that do not load are named, never counted as
/// none (I6).
fn estimate_line(head: &Path, components: &[String]) -> String {
    let all = match check::all_cases_from(head, &head.join(CASES), None) {
        Ok(all) => all,
        Err(why) => return format!("estimate: none, the cases do not load: {why}"),
    };
    let cases = all
        .iter()
        .filter(|c| components.iter().any(|n| suite_of(n) == c.component))
        .count();

    format!(
        "estimate: {} cases, {}, {PARALLEL} at a time",
        cases,
        plan::estimate(cases, PARALLEL)
    )
}

/// Stages `token` under `--dir`.
fn stage_command(
    flags: &Flags,
    token: Option<&str>,
    stdout: &mut dyn Write,
) -> Result<u8, Problem> {
    only(flags, &["dir"])?;
    let dir = required(flags, "dir")?;
    let token = token.ok_or_else(|| Failed(format!("{TOKEN_VAR} is not set")))?;
    credential::stage(Path::new(&dir), token)?;
    let _ = writeln!(stdout, "staged the Claude token under {dir}");

    Ok(EXIT_OK)
}

/// Rewrites the model of the agent `--override` names in `--tree`.
fn override_command(flags: &Flags, stdout: &mut dyn Write) -> Result<u8, Problem> {
    only(flags, &["tree", "override"])?;
    let tree = required(flags, "tree")?;
    let given = required(flags, "override")?;
    let over = override_model::parse(&given)?;
    over.apply(Path::new(&tree))?;
    let _ = writeln!(stdout, "{} now runs on {}", over.agent, over.model);

    Ok(EXIT_OK)
}

/// The scrubber for the token staged under `--credential`, when given,
/// and `token`; refused when either is too short for it to match.
fn scrubber(flags: &Flags, token: Option<&str>) -> Result<Scrubber, Problem> {
    let staged = one(flags, "credential")?
        .map(|dir| credential::read(Path::new(&dir)))
        .transpose()?;
    let secrets: Vec<&str> = staged.as_deref().into_iter().chain(token).collect();

    Ok(Scrubber::guarded(&secrets)?)
}

/// Scrubs every `--path`, a file or a directory, and fails closed when
/// it found the token.
fn scrub_command(
    flags: &Flags,
    token: Option<&str>,
    stdout: &mut dyn Write,
) -> Result<u8, Problem> {
    only(flags, &["credential", "path"])?;
    let paths = flags
        .get("path")
        .filter(|p| !p.is_empty())
        .ok_or_else(|| Usage("--path is required".to_owned()))?;
    let scrubber = scrubber(flags, token)?;
    let mut count = 0;
    for path in paths {
        let path = Path::new(path);
        count += if path.is_dir() {
            scrubber.scrub_tree(path)?
        } else {
            scrubber.scrub_file(path)?
        };
    }
    let _ = writeln!(stdout, "redacted={count}");
    if count > 0 {
        return Err(Leaked(count));
    }

    Ok(EXIT_OK)
}

fn run_command(
    host: &dyn Host,
    flags: &Flags,
    token: Option<&str>,
    stdout: &mut dyn Write,
    stderr: &mut (dyn Write + Send),
) -> Result<u8, Problem> {
    only(
        flags,
        &[
            "out",
            "component",
            "all",
            "plan",
            "checkout",
            "tree",
            "cases",
            "base-cases",
            "model",
            "repetitions",
            "passes",
            "parallel",
            "deadline",
            "credential",
        ],
    )?;
    let located = one(flags, "credential")?
        .map(|dir| credential::locate(Path::new(&dir)))
        .transpose()?;
    let confined = located.as_deref().map(|dir| Confined::new(host, dir));
    let host: &dyn Host = match &confined {
        Some(confined) => confined,
        None => host,
    };
    let (checkout, tree, cases) = places(flags)?;
    // A key-shaped text a file of the trees holds is theirs: an agent
    // that reads the file leaked nothing.
    let mut theirs = secret::shaped_under(&checkout, located.as_deref())?;
    theirs.extend(secret::shaped_under(&tree, located.as_deref())?);
    let scrubber = scrubber(flags, token)?.sparing(theirs);
    let out = PathBuf::from(required(flags, "out")?);
    let options = Options {
        checkout: checkout.clone(),
        tree,
        cases,
        base_cases: base_cases(flags)?,
        model: one(flags, "model")?,
        repetitions: number(flags, "repetitions")?,
        passes: number(flags, "passes")?,
        parallel: number(flags, "parallel")?.unwrap_or(PARALLEL).max(1),
        deadline: Duration::from_secs(
            number(flags, "deadline")?.map_or(DEADLINE_SECONDS, |s| s as u64),
        ),
        out,
    };
    // What the run takes for no leak, and what the consent moved (I6).
    let moved = options.base_cases.as_ref().and_then(consent_line);
    for line in scrubber.spares().into_iter().chain(moved) {
        let _ = writeln!(stderr, "{line}");
    }
    let components = selected(flags, &checkout)?;
    if components.is_empty() {
        let _ = writeln!(stdout, "nothing to evaluate");
        write_outputs(&options.out, &Scorecard::default())?;
        return Ok(EXIT_OK);
    }
    // Each line goes out as it happens, with the time since the run began,
    // so a long evaluation shows what it is doing.
    let started = Instant::now();
    let stderr = Mutex::new(stderr);
    let leaks = AtomicUsize::new(0);
    let scorecard = evaluate(host, &options, &components, &|line| {
        let (line, n) = scrubber.scrub(line);
        leaks.fetch_add(n, Ordering::SeqCst);
        if let Ok(mut out) = stderr.lock() {
            let _ = writeln!(out, "[+{}] {line}", clock(started.elapsed()));
        }
    })?;
    write_outputs(&options.out, &scorecard)?;
    // What the runs wrote is scrubbed before anything prints or keeps it.
    let in_files = scrubber.scrub_tree(&options.out)?;
    let (markdown, in_card) = scrubber.scrub(&scorecard.markdown());
    let _ = write!(stdout, "{markdown}");
    let count = leaks.load(Ordering::SeqCst) + in_files + in_card;
    if count > 0 {
        return Err(Leaked(count));
    }

    Ok(if scorecard.passed() {
        EXIT_OK
    } else {
        EXIT_FAILURE
    })
}

/// The plan `plan --out` wrote to `file`.
fn read_plan(file: &str) -> Result<Vec<Planned>, Problem> {
    let text = fs::read_to_string(file).map_err(|e| format!("read {file}: {e}"))?;

    Ok(serde_json::from_str(&text).map_err(|e| format!("read {file}: {e}"))?)
}

/// Main's cases, when `--base-cases` names them, with the case files
/// the plan of `--plan` says a stakeholder comment consents to: those
/// judge as the pull request has them (ENG-21).
fn base_cases(flags: &Flags) -> Result<Option<check::Base>, Problem> {
    let Some(cases) = one(flags, "base-cases")? else {
        return Ok(None);
    };
    let planned = match one(flags, "plan")? {
        Some(file) => read_plan(&file)?,
        None => Vec::new(),
    };
    let consented = planned
        .iter()
        .flat_map(|p| p.consented.iter().map(|file| case_of(&p.component, file)))
        .collect();

    Ok(Some(check::Base {
        cases: PathBuf::from(cases),
        consented,
    }))
}

/// What a run says of the cases the stakeholder's consent moved from
/// main's version to the pull request's, so the exception shows (I6);
/// nothing when it moved none.
fn consent_line(base: &check::Base) -> Option<String> {
    let names: Vec<String> = base
        .consented
        .iter()
        .map(|(component, name)| format!("{component}/{name}"))
        .collect();

    (!names.is_empty()).then(|| {
        format!(
            "by the stakeholder's consent the pull request's version judges {}: {}",
            counted(names.len(), "case"),
            names.join(", ")
        )
    })
}

/// The case the file `file` of `component`'s suite holds, by its
/// component and name.
fn case_of(component: &str, file: &str) -> (String, String) {
    let name = file.strip_suffix(".toml").unwrap_or(file);

    (suite_of(component), name.to_owned())
}

/// The components `run` was asked for: named, all, or a plan's.
fn selected(flags: &Flags, checkout: &Path) -> Result<Vec<String>, Problem> {
    let named = flags.get("component").cloned().unwrap_or_default();
    let all = flags.contains_key("all");
    let planned = one(flags, "plan")?;
    let mut out: Vec<String> = match (named.is_empty(), all, planned) {
        (false, false, None) => named,
        (true, true, None) => component::names(checkout)?,
        (true, false, Some(file)) => {
            let planned = read_plan(&file)?;
            planned.into_iter().map(|p| p.component).collect()
        }
        _ => {
            return Err(Usage(
                "name components with --component, or --all, or --plan FILE, one of the three"
                    .to_owned(),
            ));
        }
    };
    if out.iter().any(String::is_empty) {
        return Err(Usage("--component needs a value".to_owned()));
    }
    out.sort();
    out.dedup();

    Ok(out)
}

/// `elapsed` as minutes and seconds, `04:05`; with hours, `1:04:05`.
fn clock(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// `n` of `noun`, in the plural unless it is one.
fn counted(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// Evaluates `components` as `options` say, each case of each up to
/// its repetitions until decided, `options.parallel` cases at once,
/// telling `progress` about each run.
///
/// # Errors
///
/// Fails when the cases have a problem, a component is unknown or has
/// no cases, or the run directory cannot be made.
pub fn evaluate(
    host: &dyn Host,
    options: &Options,
    components: &[String],
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Scorecard, String> {
    let problems = check::problems_from(
        &options.checkout,
        &options.tree,
        &options.cases,
        options.base_cases.as_ref(),
        Some(components),
    );
    if !problems.is_empty() {
        return Err(format!(
            "the cases have problems; fix them before a run:\n{}",
            problems.join("\n")
        ));
    }
    let base = options.base_cases.as_ref();
    let cases = check::all_cases_from(&options.checkout, &options.cases, base)?;
    let mut jobs: Vec<(Component, Case)> = Vec::new();
    let mut suites: Vec<SuiteRecord> = Vec::new();
    for name in components {
        let component = component::load(&options.tree, name)?;
        let own: Vec<&Case> = cases
            .iter()
            .filter(|c| c.component == suite_of(name))
            .collect();
        suites.push(SuiteRecord {
            component: name.clone(),
            model: options
                .model
                .clone()
                .unwrap_or_else(|| component.model.clone()),
            hash: hash(&component.text),
            cases: Vec::new(),
        });
        jobs.extend(own.into_iter().map(|c| (component.clone(), c.clone())));
    }
    fs::create_dir_all(options.out.join(RUNS))
        .map_err(|e| format!("make {}: {e}", options.out.join(RUNS).display()))?;
    let total = jobs.len();
    progress(&format!(
        "evaluating {} of {}, {} at a time",
        counted(total, "case"),
        counted(components.len(), "component"),
        options.parallel
    ));
    let queue = Mutex::new(jobs);
    let records: Mutex<Vec<CaseRecord>> = Mutex::new(Vec::new());
    let worktrees = Mutex::new(());
    thread::scope(|scope| {
        for _ in 0..options.parallel {
            scope.spawn(|| worker(host, options, &queue, &records, &worktrees, total, progress));
        }
    });
    let mut records = records.into_inner().unwrap_or_default();
    records.sort_by(|a, b| (&a.component, &a.name).cmp(&(&b.component, &b.name)));
    for suite in &mut suites {
        suite.cases = records
            .iter()
            .filter(|r| r.component == suite.component)
            .cloned()
            .collect();
    }

    Ok(Scorecard { suites })
}

/// Takes cases off `queue` until it is empty, running each and
/// keeping its record; `total` is how many cases the evaluation holds.
fn worker(
    host: &dyn Host,
    options: &Options,
    queue: &Mutex<Vec<(Component, Case)>>,
    records: &Mutex<Vec<CaseRecord>>,
    worktrees: &Mutex<()>,
    total: usize,
    progress: &(dyn Fn(&str) + Sync),
) {
    loop {
        let next = queue.lock().ok().and_then(|mut q| q.pop());
        let Some((component, case)) = next else {
            return;
        };
        let record = run_case(host, options, &component, &case, worktrees, progress);
        let decided = records.lock().map_or(0, |mut records| {
            records.push(record);
            records.len()
        });
        progress(&format!("{decided}/{total} cases decided"));
    }
}

/// Runs `case` for `component` until decided, each run in its own
/// directory under the run directory, the world torn down after it.
fn run_case(
    host: &dyn Host,
    options: &Options,
    component: &Component,
    case: &Case,
    worktrees: &Mutex<()>,
    progress: &(dyn Fn(&str) + Sync),
) -> CaseRecord {
    let repetitions = options.repetitions.unwrap_or(case.repetitions);
    let passes = options
        .passes
        .unwrap_or(case.passes)
        .min(repetitions)
        .max(1);
    let mut record = CaseRecord {
        component: component.name.clone(),
        name: case.name.clone(),
        kind: case.kind.clone(),
        title: case.title.clone(),
        repetitions,
        passes,
        runs: Vec::new(),
        passed: false,
    };
    for n in 1..=repetitions {
        let dir = options
            .out
            .join(RUNS)
            .join(&component.name)
            .join(&case.name)
            .join(n.to_string());
        progress(&format!(
            "{}/{} run {n}: started",
            component.name, case.name
        ));
        let run = one_run(host, options, component, case, &dir, worktrees);
        progress(&format!(
            "{}/{} run {n}: {} ({:.4} USD, {} turns){}{}",
            component.name,
            case.name,
            if run.passed { "passed" } else { "failed" },
            run.cost,
            run.turns,
            if run.failures.is_empty() {
                String::new()
            } else {
                format!(": {}", run.failures.join("; "))
            },
            if run.slips.is_empty() {
                String::new()
            } else {
                format!("; slipped: {}", run.slips.join("; "))
            }
        ));
        record.runs.push(run);
        let (passed, failed) = (
            record.runs.iter().filter(|r| r.passed).count(),
            record.runs.iter().filter(|r| !r.passed).count(),
        );
        if let Some(verdict) = decided(passed, failed, repetitions, passes) {
            record.passed = verdict;
            break;
        }
    }

    record
}

/// The report of a run of a `kind`'s as the review would read it from
/// `log`, for the record: a specialist's assembled, its ids held to
/// `known`, a generalist's weighing read from its whole log and a
/// consultant's answer, so no line of a generalist's reads as a
/// specialist's kept in no form. A run that did not run is headed so,
/// and a specialist's cut off before it stated anything ends with the
/// review's own outcome, never a clean pass.
fn record_report(kind: Kind, log: &RunLog, known: &BTreeSet<String>) -> String {
    use review_gate::report::{
        CUT_BEFORE_STATING, assemble, split_with, states_nothing, with_outcome,
    };
    if !log.ran() {
        let why = format!("its run ended with {}", log.subtype);
        return assemble(&log.texts, &log.answer, Some(&why));
    }
    match kind {
        Kind::Generalist => return format!("{}\n", report::weighing(&log.texts, &log.answer)),
        Kind::Consultant => return format!("{}\n", log.answer.trim_end()),
        Kind::Specialist => {}
    }
    let clean = split_with(&assemble(&log.texts, &log.answer, None), Some(known)).clean;
    let ending = if !log.succeeded() && states_nothing(&log.texts, &log.answer) {
        CUT_BEFORE_STATING
    } else {
        &log.answer
    };
    with_outcome(&clean, ending)
}

/// One run of `case` for `component` under `dir`: the world built, the
/// component run, its log and the report assembled from it kept, the
/// grade written, the world torn down.
fn one_run(
    host: &dyn Host,
    options: &Options,
    component: &Component,
    case: &Case,
    dir: &Path,
    worktrees: &Mutex<()>,
) -> RunRecord {
    if let Err(e) = fs::create_dir_all(dir) {
        return RunRecord::failed(&format!("make {}: {e}", dir.display()));
    }
    let world_dir = dir.join("world");
    let result = world::build(
        host,
        &options.checkout,
        &options.tree,
        component,
        case,
        &world_dir,
        worktrees,
    )
    .and_then(|world| {
        let log_path = dir.join("log.jsonl");
        let command = runner::command(
            component,
            &world,
            options.model.as_deref(),
            &log_path,
            options.deadline,
        );
        let log = runner::run(host, &command)?;
        // The ids a finding may cite, read from the world's two trees
        // as the review reads them from its work directory.
        let known = requirements::ids(&world.main)?;
        // The report as the review would read it from the log, for the
        // record, whatever result the run ended with.
        let report_path = dir.join("report.md");
        let written = fs::write(&report_path, record_report(component.kind, &log, &known));
        let graded = grade::grade(component, case, &log, &known);
        let mut record = RunRecord::new(&log, graded.failures, graded.slips);
        record.notes.clone_from(&world.notes);
        // A record that cannot be written fails no run, but it is noted
        // on it (I6).
        if let Err(e) = written {
            record
                .notes
                .push(format!("write {}: {e}", report_path.display()));
        }
        let mut grade = if record.passed {
            "passed\n".to_owned()
        } else {
            format!("{}\n", record.failures.join("\n"))
        };
        for slip in &record.slips {
            grade.push_str(&format!("slip: {slip}\n"));
        }
        for note in &record.notes {
            grade.push_str(&format!("note: {note}\n"));
        }
        let grade_path = dir.join("grade.txt");
        if let Err(e) = fs::write(&grade_path, grade) {
            record
                .notes
                .push(format!("write {}: {e}", grade_path.display()));
        }
        Ok(record)
    });
    let mut record = result.unwrap_or_else(|e| RunRecord::failed(&e));
    // A world left behind fails no run, but it is noted on it (I6).
    if let Err(e) = world::teardown(host, &options.checkout, &world_dir, worktrees) {
        record.notes.push(format!("tear down: {e}"));
    }
    if let Err(e) = fs::remove_dir_all(&world_dir)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        record
            .notes
            .push(format!("remove {}: {e}", world_dir.display()));
    }

    record
}

/// Writes the scorecard, its published lines, the gate's findings and
/// the report under `out`.
fn write_outputs(out: &Path, scorecard: &Scorecard) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| format!("make {}: {e}", out.display()))?;
    let write = |name: &str, text: String| {
        fs::write(out.join(name), text)
            .map_err(|e| format!("write {}: {e}", out.join(name).display()))
    };
    let json = serde_json::to_string_pretty(scorecard).map_err(|e| e.to_string())?;
    write(SCORECARD_JSON, format!("{json}\n"))?;
    write(
        SCORECARD_TEXT,
        published::render(&published::lines(scorecard)),
    )?;
    let findings =
        serde_json::to_string_pretty(&scorecard.findings(&file_of)).map_err(|e| e.to_string())?;
    write(FINDINGS_JSON, format!("{findings}\n"))?;
    write(REPORT_MD, scorecard.markdown())
}

/// Reads a scorecard a run wrote.
fn read_scorecard(file: &str) -> Result<Scorecard, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("read {file}: {e}"))?;

    serde_json::from_str(&text).map_err(|e| format!("read {file}: {e}"))
}

fn compare_command(flags: &Flags, stdout: &mut dyn Write) -> Result<u8, Problem> {
    only(flags, &["published", "scorecard"])?;
    let published_file = required(flags, "published")?;
    let scorecard = read_scorecard(&required(flags, "scorecard")?)?;
    let text =
        fs::read_to_string(&published_file).map_err(|e| format!("read {published_file}: {e}"))?;
    let published = published::parse(&text).map_err(|e| format!("{published_file}: {e}"))?;
    let comparisons = compare::compare(&published, &published::lines(&scorecard));
    let _ = write!(stdout, "{}", compare::render(&comparisons));

    Ok(EXIT_OK)
}

fn publish_command(flags: &Flags, stdout: &mut dyn Write) -> Result<u8, Problem> {
    only(flags, &["scorecard", "into"])?;
    let scorecard = read_scorecard(&required(flags, "scorecard")?)?;
    let into = required(flags, "into")?;
    let existing = match fs::read_to_string(&into) {
        Ok(text) => published::parse(&text).map_err(|e| format!("{into}: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(Failed(format!("read {into}: {e}"))),
    };
    let new = published::lines(&scorecard);
    let merged = published::merge(existing, new.clone());
    fs::write(&into, published::render(&merged)).map_err(|e| format!("write {into}: {e}"))?;
    let _ = writeln!(stdout, "published {} components into {into}", new.len());

    Ok(EXIT_OK)
}

#[cfg(test)]
mod tests;
