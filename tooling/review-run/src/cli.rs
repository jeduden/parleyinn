//! The `review-run` command line: a work directory in, the one the
//! review workflow prepares (main's checkout with the pull request's
//! tree in `pr-head/`, its diff in `pr.diff`, the bundle's printed
//! output in `class.txt` and what it wrote under `review/`), whose
//! SRS in both trees names the ids a specialist's finding may cite; the
//! review outcome, the agents consulted, their answers and their usage
//! written under `review/`, with each run's log under `review/logs/`
//! and each specialist's report, assembled from its log, under
//! `review/reports/`.
//! It also writes what the review did not review whole,
//! `review/gaps.json` and `review/not-reviewed.md`, the lines of the
//! specialists' reports it set aside as no finding or read off their
//! form, `review/ignored.json`, and what it ran on,
//! `review/run-id.json`, and what this review spent, `review/spend.json`,
//! holding its runs to the pull request's cap beside what
//! `--spent-before` says its earlier reviews spent, the sum the next
//! review's workflow step takes of every one's kept spend. Given `--only` a gap list and `--from` an
//! earlier run's review directory, it runs only what that run left
//! without an accepted answer, or whose answer key changed, and decides
//! the review as a full run would. Given `--answers` a store, it takes
//! from it every accepted answer stored under an unchanged key, and
//! keeps there every accepted answer it runs for, unless
//! `--answers-read-only`; `review-run answers drop` takes one out.
//! It prints the verdict and the counts for the workflow's step
//! outputs, and each run as it ends on standard error, then what was
//! not reviewed.
//! Given `--credential` the directory a staging step wrote the access
//! token into, it points every agent there and refuses it every read of
//! it; every text it writes or prints is first scrubbed of that token
//! and of the one it holds itself, and a review that found one requests
//! changes, names the leak in a blocking finding and fails (ENG-28).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use review_eval::credential::{self, Confined};
use review_eval::host::Host;
use review_eval::secret::Scrubber;
use serde::Serialize;

use crate::answers;
use crate::breaker;
use crate::controls::{ABORTED, Fraction, OVER_BUDGET, SystemClock};
use crate::findings::{self, Tracked};
use crate::gaps::{self, GAPS, Gap, NOT_REVIEWED};
use crate::interdiff::{self, Mode};
use crate::key::{self, Keys};
use crate::leak;
use crate::live;
use crate::outcome::{Decision, decide};
use crate::plan::{self, report_file};
use crate::previous;
use crate::reading::{IGNORED, ReportLine};
use crate::resume::{self, Resume};
use crate::round;
use crate::run::{self, AgentRun, Options};
use crate::run_id::{self, RUN_ID};
use crate::sessions::{self, Sessions};
use crate::stall;
use crate::store::Store;
use crate::usage::{self, AgentUsage};
use crate::{ANSWERS, CONSULTED, OUTCOME, USAGE as USAGE_FILE};

/// The review was decided and its files written, whatever it decided.
pub const EXIT_OK: u8 = 0;
/// The review could not run: its plan does not read, or a file could
/// not be written.
pub const EXIT_FAILURE: u8 = 1;
/// The command line is wrong.
pub const EXIT_USAGE: u8 = 2;

/// How to call it.
pub const USAGE: &str = "usage: review-run --workdir DIR [--parallel N] [--deadline SECONDS] \
[--head-sha SHA] [--only GAPS --from DIR] [--max-cost-usd USD] [--spent-before USD] \
[--breaker-fraction N/D] \
[--answers DIR [--answers-read-only]] [--previous FINDINGS] \
[--round ROUND --round-ancestor yes|no] [--max-resumes N] [--summary FILE] \
[--credential DIR] [--sessions DIR]\n\
       review-run answers drop KEY --answers DIR\n\
       review-run usage --workdir DIR --out DIR [--previous USAGE_JSON] [--previous-missing REASON] [--spent-before USD] [--credential DIR]";

/// The command line, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    pub workdir: String,
    pub options: Options,
    /// The head commit reviewed, when given; else `pr-head`'s.
    pub head: Option<String>,
    /// The gap list and the earlier run's review directory a resumed
    /// review runs from.
    pub resume: Option<(String, String)>,
    /// The job summary the table of every run is added to, when given.
    pub summary: Option<String>,
    /// The answer store, when given, and whether it is read alone.
    pub answers: Option<(String, bool)>,
    /// The previous review's kept findings, when given.
    pub previous: Option<String>,
    /// The previous review's round record and whether its head is an
    /// ancestor of this head, when given (ENG-47).
    pub round: Option<round::Prior>,
    /// How many resumes in a row may end in the same gap before its
    /// agent is not run again.
    pub max_resumes: u32,
    /// The directory the Claude token was staged in, when given.
    pub credential: Option<String>,
    /// The directory a generalist's harness session is kept in between
    /// reviews, when given; off without it.
    pub sessions: Option<String>,
}

/// Runs the command on `args` and returns its exit code. It is `main`
/// without the process: `host` starts the agents. A review that could
/// not run prints why as `failed=<reason>` in place of its outputs.
pub fn run(
    host: &dyn Host,
    args: impl IntoIterator<Item = String>,
    stdout: &mut dyn Write,
    stderr: &mut (dyn Write + Send),
) -> u8 {
    run_with(host, args, None, stdout, stderr)
}

/// [`run`], handed `token`, the Claude token the process holds, when
/// it holds one: a form every text it writes or prints is scrubbed of.
pub fn run_with(
    host: &dyn Host,
    args: impl IntoIterator<Item = String>,
    token: Option<&str>,
    stdout: &mut dyn Write,
    stderr: &mut (dyn Write + Send),
) -> u8 {
    let args: Vec<String> = args.into_iter().collect();
    if let Some(rest) = answers::subcommand(&args) {
        return answers::run(&rest, stdout, stderr);
    }
    if let Some(rest) = crate::usage_report::subcommand(&args) {
        return crate::usage_report::run(&rest, stdout, stderr);
    }
    if let Some(rest) = previous::subcommand(&args) {
        return previous::run(&rest, stdout, stderr);
    }
    let args = match parse(args) {
        Ok(parsed) => parsed,
        Err(msg) => {
            let _ = writeln!(stderr, "review-run: {msg}\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let errors = Mutex::new(stderr);
    let progress = |line: &str| {
        let mut out = errors.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(out, "review-run: {line}");
    };
    let guarded = guard(&args, token).and_then(|(scrubber, located)| {
        if let Some(line) = scrubber.spares() {
            progress(&line);
        }
        let confined = located.as_deref().map(|dir| Confined::new(host, dir));
        let host: &dyn Host = match &confined {
            Some(confined) => confined,
            None => host,
        };
        let leaks = AtomicUsize::new(0);
        let scrubbed = |line: &str| {
            let (line, n) = scrubber.scrub(line);
            leaks.fetch_add(n, Ordering::SeqCst);
            progress(&line);
        };
        let reviewed =
            review(host, &args, &scrubber, &leaks, &scrubbed).map_err(|msg| scrubber.scrub(&msg).0);
        // The run list and the run report, after every run, best effort:
        // built from the files above, already scrubbed, and scrubbed
        // again, so a form they hold fails the review (ENG-28).
        let failure = reviewed.as_ref().err().map(String::as_str);
        let found = leak::report(&scrubber, Path::new(&args.workdir), failure, &scrubbed);
        with_leaks(reviewed, found)
    });
    match guarded {
        // The step outputs carry the verdict to the workflow: one that
        // does not print fails the step rather than leave them empty (I6).
        Ok(printed) => match write!(stdout, "{printed}") {
            Ok(()) => EXIT_OK,
            Err(e) => {
                progress(&format!("print the step outputs: {e}"));
                EXIT_FAILURE
            }
        },
        Err(msg) => {
            progress(&msg);
            // Printed too, for the job summary of a review that failed;
            // the line above already holds it should this not print.
            let _ = writeln!(stdout, "failed={}", msg.replace('\n', " "));
            EXIT_FAILURE
        }
    }
}

/// What a review runs on, read and prepared before any agent runs.
struct Prepared {
    plan: plan::Plan,
    known: std::collections::BTreeSet<String>,
    keys: Option<Keys>,
    store: Option<Store>,
    id: run_id::RunId,
    resume: Option<Resume>,
    /// The previous review's kept findings, when given.
    previous: Option<Vec<Tracked>>,
    max_resumes: u32,
    /// What kind of round this is (ENG-47).
    mode: Mode,
    /// The digest of each file's diff, when the diff read.
    now: Option<BTreeMap<String, String>>,
    /// Whether a round record or the diff did not read.
    unreadable: bool,
    /// What an interdiff round wrote over, to put back for a full one.
    restore: Vec<(PathBuf, String)>,
    /// What the rounds of this run before this one charged.
    earlier: f64,
    /// The kept harness sessions a generalist may resume, when given.
    sessions: Option<Sessions>,
}

/// Reads the review `args` name: its plan, the ids its reports may cite,
/// each agent's answer key, its store, what it runs on, and, resumed,
/// what it keeps of the earlier run.
///
/// # Errors
///
/// Fails when the plan, the SRS or the earlier run does not read.
fn prepare(
    host: &dyn Host,
    args: &Args,
    progress: &(dyn Fn(&str) + Sync),
    after: Option<bool>,
) -> Result<Prepared, String> {
    let workdir = Path::new(&args.workdir);
    let split = args.options.split;
    let mut plan = plan::read(workdir)?;
    let previous = match &args.previous {
        Some(path) => {
            let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
            Some(findings::parse(&text).map_err(|e| format!("{path}: {e}"))?)
        }
        None => None,
    };
    let (prior, prev) = (args.round.as_ref(), previous.as_deref());
    let rounded = round::of(workdir, prior, &mut plan, prev, after, progress)?;
    let round::Rounded {
        mode,
        now,
        unreadable,
        restore,
    } = rounded;
    // Read before any agent runs: an SRS that does not read fails the
    // review before it costs anything.
    let known = review_eval::requirements::ids(workdir)?;
    let head = args
        .head
        .clone()
        .or_else(|| run_id::git_head(&workdir.join("pr-head")));
    let version = key::claude_version(host, workdir);
    let keys = match &version {
        Ok(v) => Some(Keys::compute(workdir, &plan, v, split)),
        Err(e) => {
            progress(&format!(
                "the answer keys are unknown, so no answer is reused or stored: {e}"
            ));
            None
        }
    };
    let store = args.answers.as_ref().map(|(dir, read_only)| Store {
        dir: dir.into(),
        read_only: *read_only,
    });
    let mut id = run_id::compute(workdir, &plan, head, split, keys.as_ref());
    id.claude = version.ok();
    let resume = match &args.resume {
        Some((only, from)) => {
            let resume = resumed(
                workdir,
                &plan,
                &id,
                (only, from, args.max_resumes),
                progress,
            )?;
            id.resumed_from = Some(from.clone());
            Some(resume)
        }
        None => None,
    };

    let sessions = kept_sessions(args, id.head.clone(), &mode);

    Ok(Prepared {
        plan,
        known,
        keys,
        store,
        id,
        resume,
        previous,
        max_resumes: args.max_resumes,
        mode,
        now,
        unreadable,
        restore,
        earlier: 0.0,
        sessions,
    })
}

/// The kept harness sessions `args` name, for a review of `head` in
/// round `mode`: the previous review's head is its round record's.
fn kept_sessions(args: &Args, head: Option<String>, mode: &Mode) -> Option<Sessions> {
    let dir = args.sessions.as_ref()?;
    let credential =
        (args.credential.as_deref()).and_then(|dir| credential::locate(Path::new(dir)).ok());
    let previous_head = (args.round.as_ref())
        .and_then(|prior| round::read(&prior.file).ok())
        .map(|round| round.head);

    Some(Sessions {
        dir: dir.into(),
        workdir: fs::canonicalize(&args.workdir).unwrap_or_else(|_| PathBuf::from(&args.workdir)),
        config: sessions::config_of(
            credential.as_deref(),
            std::env::var(credential::CONFIG_VAR).ok().as_deref(),
            std::env::var("HOME").ok().as_deref(),
        ),
        head,
        previous_head,
        interdiff: matches!(mode, Mode::Interdiff(_)),
        now: Box::new(sessions::unix_now),
    })
}

/// `reviewed`, failed when `found` forms of the token turned up in what
/// the run list and report hold; a review that failed already keeps its
/// own message and names the leak after it, so it asks for the rotation.
fn with_leaks(reviewed: Result<String, String>, found: usize) -> Result<String, String> {
    match (reviewed, found) {
        (Ok(_), n) if n > 0 => Err(leak::reason(n)),
        (Err(msg), n) if n > 0 => Err(format!("{msg}; {}", leak::reason(n))),
        (reviewed, _) => reviewed,
    }
}

/// The scrubber for the token staged under `args`' credential and
/// `token`, and that credential's directory, located. A key-shaped
/// text a file of the work directory holds, main's tree or the pull
/// request's, is the tree's own and no leak; the credential's
/// directory is no part of either.
///
/// # Errors
///
/// Fails when the credential does not resolve or read, a token is too
/// short for the scrub to match, or the work directory does not read.
fn guard(args: &Args, token: Option<&str>) -> Result<(Scrubber, Option<PathBuf>), String> {
    let located = args
        .credential
        .as_deref()
        .map(|dir| credential::locate(Path::new(dir)))
        .transpose()?;
    let staged = located.as_deref().map(credential::read).transpose()?;
    let secrets: Vec<&str> = staged.as_deref().into_iter().chain(token).collect();

    let workdir = Path::new(&args.workdir);
    let theirs = review_eval::secret::shaped_under(workdir, located.as_deref())?;

    Ok((Scrubber::guarded(&secrets)?.sparing(theirs), located))
}

/// Runs the review `args` name and writes its files, each scrubbed by
/// `scrubber`, counting into `leaks` every form of the token it
/// replaced; returns the step outputs to print.
///
/// # Errors
///
/// Fails when the review could not run, or found the token.
fn review(
    host: &dyn Host,
    args: &Args,
    scrubber: &Scrubber,
    leaks: &AtomicUsize,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<String, String> {
    let p = prepare(host, args, progress, None)?;
    let done = one_round(host, args, &p, scrubber, leaks, progress)?;
    if !interdiff::follows_full(&p.mode, done.open_blocking) {
        return Ok(done.outputs);
    }
    // An interdiff round approves nothing: a full round of this head
    // follows in this run, charged what the interdiff round spent
    // (ENG-47).
    progress(
        "the interdiff round left no open blocking finding, so a full round of this head follows",
    );
    round::put_back(&p.restore)?;
    let mut next = args.clone();
    next.options.spent_before += done.charged;
    let mut full = prepare(host, &next, progress, Some(p.unreadable))?;
    full.earlier = done.charged;

    Ok(one_round(host, &next, &full, scrubber, leaks, progress)?.outputs)
}

/// What one round of a review came to.
struct Done {
    /// The step outputs to print.
    outputs: String,
    /// How many blocking findings the outcome holds, carried ones too.
    open_blocking: usize,
    /// What this run charged so far, the rounds before this one's too.
    charged: f64,
}

/// Runs one round of the review `p` prepared and writes its files.
///
/// # Errors
///
/// Fails when the round could not run, or found the token.
fn one_round(
    host: &dyn Host,
    args: &Args,
    p: &Prepared,
    scrubber: &Scrubber,
    leaks: &AtomicUsize,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Done, String> {
    let workdir = Path::new(&args.workdir);
    let options = args.options;
    let mut runs = run::review_on(&run::Review {
        host,
        clock: &SystemClock::default(),
        workdir,
        plan: &p.plan,
        known: &p.known,
        options,
        resume: p.resume.as_ref(),
        keys: p.keys.as_ref(),
        store: p.store.as_ref(),
        scrubber: Some(scrubber),
        sessions: p.sessions.as_ref(),
        progress,
    })?;
    scrub_agent_output(workdir, scrubber, leaks, &mut runs)?;
    let written = Written {
        workdir,
        scrubber,
        leaks,
    };
    let decision = decision(workdir, &p.plan, &runs, &p.known, options.breaker, progress);
    let summary = args.summary.as_deref().map(Path::new);

    record(&written, p, (&runs, decision), summary, progress)
}

/// Writes the review's files from `decision`, decided on `runs` of the
/// review `p` prepared, and returns the step outputs; tells `progress`
/// what was resumed and what was not reviewed, adds the table of the
/// runs to the job summary `summary` names, and fails closed on a
/// leaked token.
fn record(
    written: &Written,
    p: &Prepared,
    (runs, decision): (&[AgentRun], Decision),
    summary: Option<&Path>,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Done, String> {
    let held = held_back(&decision.not_reviewed);
    let Decision {
        mut outcome,
        consulted,
        answers,
        weighings,
        not_reviewed,
        ignored,
    } = decision;
    if let Some(line) = from_store_line(runs) {
        outcome.summary.push_str(&line);
    }
    let usage = usage::usage(runs, p.resume.as_ref().map(|r| r.from.as_str()));
    // First, so what the runs cost is kept however the rest goes.
    written.whole(
        crate::spend::SPEND,
        &crate::spend::text(usage::charged(runs) + p.earlier),
    )?;
    let stalls = stall::tally(
        &not_reviewed,
        p.resume.as_ref().map_or(&[][..], |r| r.stalls.as_slice()),
    );
    let stalled = stall::amend(&mut outcome, &stalls, p.max_resumes)
        + follow(written, p, &mut outcome, &weighings)?;
    let open_blocking = outcome
        .findings
        .iter()
        .filter(|f| f.severity == review_gate::BLOCKING)
        .count();
    let round_kept = keep_round(written, p, not_reviewed.is_empty(), progress)?;
    written.json::<Vec<stall::Stall>>(stall::STALLS, &stalls)?;
    let reused = runs.iter().filter(|r| r.reused).count();
    let store_failed = runs.iter().filter(|r| r.store_failed).count();
    written.json(CONSULTED, &consulted)?;
    written.json(ANSWERS, &answers)?;
    written.json::<Vec<AgentUsage>>(USAGE_FILE, &usage)?;
    written.json::<Vec<Gap>>(GAPS, &not_reviewed)?;
    written.json::<Vec<ReportLine>>(IGNORED, &ignored)?;
    written.text(NOT_REVIEWED, &gaps::markdown(&not_reviewed))?;
    written.json(RUN_ID, &p.id)?;
    if let Some(path) = summary {
        add_scrubbed_to_summary(path, runs, written, progress);
        add_to_summary_scrubbed(path, &p.mode.summary(), written, progress);
    }
    // The outcome goes last, so a leak any file above held is in it.
    let leaked = written.leaks.load(Ordering::SeqCst);
    if leaked > 0 {
        leak::fail_closed(&mut outcome, leaked);
    }
    written.json(OUTCOME, &outcome)?;
    if let Some(resume) = &p.resume {
        progress(&resumed_line(resume, runs));
    }
    tell(&ignored, &not_reviewed, progress);
    let leaked = written.leaks.load(Ordering::SeqCst);
    if leaked > 0 {
        return Err(leak::reason(leaked));
    }

    let outputs = format!(
        "verdict={}\nround={}\nround_unreadable={}\ndispatched={}\nconsulted={}\nfindings={}\ncost={:.4}\nreused={reused}\n\
         store_failed={store_failed}\nstalled={stalled}\nover_budget={}\naborted={}\n\
         ignored={}\n",
        outcome.verdict,
        p.mode.name(),
        usize::from(p.unreadable || !round_kept),
        p.plan.agents().len(),
        consulted.len(),
        outcome.findings.len(),
        usage::total(&usage),
        held.0,
        held.1,
        ignored.len(),
    );

    Ok(Done {
        outputs,
        open_blocking,
        charged: usage::charged(runs) + p.earlier,
    })
}

/// Tells `progress` what the review set aside and what it did not
/// review whole, never left for a reader to take as clean.
fn tell(ignored: &[ReportLine], not_reviewed: &[Gap], progress: &(dyn Fn(&str) + Sync)) {
    let (aside, off_form, no_form) = crate::reading::tally(ignored);
    for (said, n) in [
        ("report lines set aside as no finding", aside),
        ("finding lines read off their form", off_form),
        ("report lines kept in no form for their generalist", no_form),
    ] {
        if n > 0 {
            progress(&format!("{said}: {n}, listed in {IGNORED}"));
        }
    }
    // What was not reviewed whole is said last, never left for a
    // reader to take as clean.
    if !not_reviewed.is_empty() {
        let names: Vec<String> = not_reviewed.iter().map(Gap::label).collect();
        progress(&format!("not reviewed: {}", names.join(", ")));
    }
}

/// Keeps the round this review read, `p`'s head and the digest of
/// each file's diff, in [`interdiff::ROUND`] for the next review. When the
/// head or the diff did not read, or when the review did not `complete`
/// (an agent it dispatched was cut off, did not run or was not reviewed
/// whole, so its files were never read and its notices are no finding of
/// a reviewer), it keeps a record with no digests (and a null head when
/// none read), which makes the next review a full round, so the findings
/// artifact always holds a record; tells `progress` and returns false
/// (I6).
///
/// # Errors
///
/// Fails when the record cannot be written.
fn keep_round(
    written: &Written,
    p: &Prepared,
    complete: bool,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<bool, String> {
    let (Some(head), Some(files)) = (&p.id.head, &p.now) else {
        progress(
            "the head or the diff did not read: the round record kept has no digests, so the next review is a full round",
        );
        let round = interdiff::Round {
            head: p.id.head.clone().unwrap_or_else(|| "0".repeat(40)),
            files: BTreeMap::new(),
        };
        written.json(interdiff::ROUND, &round)?;
        return Ok(false);
    };
    if !complete {
        progress(
            "the review did not complete its agents, so no file was fully read: the round record kept has no digests, and the next review is a full round",
        );
    }
    let round = interdiff::Round {
        head: head.clone(),
        files: if complete {
            files.clone()
        } else {
            BTreeMap::new()
        },
    };
    written.json(interdiff::ROUND, &round)?;

    Ok(complete)
}

/// The review's decision from `runs` and the reports they wrote, less
/// what the breaker kept back.
fn decision(
    workdir: &Path,
    plan: &plan::Plan,
    runs: &[AgentRun],
    known: &BTreeSet<String>,
    breaker_fraction: Fraction,
    progress: &(dyn Fn(&str) + Sync),
) -> Decision {
    let reports = reports(workdir, plan, progress);
    breaker::amend(plan, decide(plan, runs, &reports, known), breaker_fraction)
}

/// Scrubs every text an agent produced before anything reads it as the
/// review's: its logs and reports on disk, its runs in memory.
fn scrub_agent_output(
    workdir: &Path,
    scrubber: &Scrubber,
    leaks: &AtomicUsize,
    runs: &mut [AgentRun],
) -> Result<(), String> {
    let mut leaked = leak::scrub_runs(scrubber, runs);
    for dir in [crate::LOGS, crate::REPORTS, review_eval::pack::PACKS] {
        leaked += scrubber.scrub_tree(&workdir.join(dir))?;
    }
    leaks.fetch_add(leaked, Ordering::SeqCst);
    Ok(())
}

/// Each of `plan`'s specialists' reports under `workdir`, by name, when
/// it wrote one; a report that is there but does not read stands as
/// none, and `progress` is told why (I6).
fn reports(
    workdir: &Path,
    plan: &plan::Plan,
    progress: &(dyn Fn(&str) + Sync),
) -> BTreeMap<String, String> {
    plan.specialists()
        .into_iter()
        .filter_map(|name| {
            let path = workdir.join(report_file(&name));
            match fs::read_to_string(&path) {
                Ok(text) => Some((name, text)),
                // A report that is there but does not read stands as
                // none, and the cause is named (I6).
                Err(e) => {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        progress(&format!("read {}: {e}", path.display()));
                    }
                    None
                }
            }
        })
        .collect()
}

/// How many of `gaps` a cost cap stopped or kept from starting, and how
/// many the breaker kept from starting: each a counted failure (I6).
fn held_back(gaps: &[Gap]) -> (usize, usize) {
    let count = |word: &str| gaps.iter().filter(|g| g.reason.starts_with(word)).count();
    (count(OVER_BUDGET), count(ABORTED))
}

/// Adds the table of `runs` to the job summary at `path`, scrubbed of
/// the token like every file, its leaks counted into `leaks`.
fn add_scrubbed_to_summary(
    path: &Path,
    runs: &[AgentRun],
    written: &Written,
    progress: &(dyn Fn(&str) + Sync),
) {
    let (table, n) = written.scrubber.scrub(&live::table(runs));
    written.leaks.fetch_add(n, Ordering::SeqCst);
    add_to_summary(path, &table, progress);
}

/// Adds the `line` to the job summary at `path`, scrubbed of the token
/// like every file, its leaks counted into `written`'s.
fn add_to_summary_scrubbed(
    path: &Path,
    line: &str,
    written: &Written,
    progress: &(dyn Fn(&str) + Sync),
) {
    let (line, n) = written.scrubber.scrub(line);
    written.leaks.fetch_add(n, Ordering::SeqCst);
    add_to_summary(path, &line, progress);
}

/// Adds `table` to the job summary at `path`; one that cannot be added
/// to is told to `progress`, and the review goes on (I6).
fn add_to_summary(path: &Path, table: &str, progress: &(dyn Fn(&str) + Sync)) {
    let added = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .and_then(|mut file| file.write_all(format!("\n{table}").as_bytes()));
    if let Err(e) = added {
        progress(&format!("add to the job summary {}: {e}", path.display()));
    }
}

/// Reads the earlier run in `from` for the gap list `only`, plans what
/// the review of `plan` on `id` in `workdir` keeps of it, tells
/// `progress` why each other agent runs again, and copies what it keeps.
///
/// # Errors
///
/// Fails when the earlier run does not read, is this run's own review
/// directory, or what it keeps cannot be copied.
fn resumed(
    workdir: &Path,
    plan: &plan::Plan,
    id: &run_id::RunId,
    (only, from, max_resumes): (&str, &str, u32),
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Resume, String> {
    let own = workdir.join(crate::REVIEW);
    if fs::canonicalize(from).ok() == fs::canonicalize(&own).ok() {
        return Err(format!(
            "--from {from} is this run's own review directory, which it writes over"
        ));
    }
    let earlier = resume::read(Path::new(only), Path::new(from))?;
    let plan_of = resume::plan(plan, &earlier, id, from, max_resumes);
    for note in &plan_of.notes {
        progress(note);
    }
    let left = resume::copy(workdir, Path::new(from), plan, &plan_of)?;
    left.iter().for_each(|note| progress(note));

    Ok(plan_of)
}

/// Tracks `outcome`'s findings, `weighings` holding each generalist's,
/// beside the previous review's when `p` has them: writes them to
/// [`findings::FINDINGS`] and [`findings::FINDINGS_NOTES`] in `workdir`,
/// adds what changed to the summary, and a blocking finding for each
/// that needs a stakeholder ruling, so the review requests changes;
/// returns how many do.
///
/// # Errors
///
/// Fails when the findings cannot be written.
fn follow(
    written: &Written,
    p: &Prepared,
    outcome: &mut review_gate::ReviewOutcome,
    weighings: &std::collections::BTreeMap<String, String>,
) -> Result<usize, String> {
    let found = findings::attributed(&outcome.findings, weighings, &p.plan);
    let run = p.id.head.as_deref().unwrap_or("unknown head");
    let mut tracking = findings::track(&found, p.previous.as_deref(), run, &|path| {
        findings::cited(written.workdir, path)
    });
    if let Some(i) = p.mode.interdiff() {
        interdiff::carry(
            &mut tracking,
            outcome,
            p.previous.as_deref().unwrap_or_default(),
            i,
        );
    }
    let rulings = findings::rulings(&tracking);
    outcome.summary.push_str(&findings::summary(&tracking));
    if !rulings.is_empty() {
        outcome.verdict = review_gate::REQUEST_CHANGES_VERDICT.to_owned();
        outcome.findings.extend(rulings.iter().cloned());
    }
    written.json(findings::FINDINGS, &tracking.kept)?;
    written.text(findings::FINDINGS_NOTES, &findings::markdown(&tracking))?;

    Ok(rulings.len())
}

/// The summary's sentence naming each agent whose answer the answer
/// store held, in plan order; none when none was.
fn from_store_line(runs: &[AgentRun]) -> Option<String> {
    let mut names: Vec<&str> = runs
        .iter()
        .filter(|r| r.from_store)
        .map(|r| r.name.as_str())
        .collect();
    names.sort_unstable();
    (!names.is_empty()).then(|| format!(" Reused from the answer store: {}.", names.join(", ")))
}

/// The line on what a resumed review kept and ran again.
fn resumed_line(resume: &Resume, runs: &[AgentRun]) -> String {
    let reused = runs.iter().filter(|r| r.reused).count();
    let again: Vec<&str> = runs
        .iter()
        .filter(|r| !r.reused)
        .map(|r| r.name.as_str())
        .collect();
    format!(
        "resumed from {}: reused {reused} agents, re-ran {} ({})",
        resume.from,
        again.len(),
        again.join(", ")
    )
}

/// Where the review writes its files, each scrubbed first, every form
/// of the token it replaced counted into `leaks`.
struct Written<'a> {
    workdir: &'a Path,
    scrubber: &'a Scrubber,
    leaks: &'a AtomicUsize,
}

impl Written<'_> {
    /// Writes `text`, scrubbed, to `rel` under the work directory.
    fn text(&self, rel: &str, text: &str) -> Result<(), String> {
        let path = self.workdir.join(rel);
        let (text, n) = self.scrubber.scrub(text);
        self.leaks.fetch_add(n, Ordering::SeqCst);
        fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))
    }

    /// Writes `text`, scrubbed, to `rel` under the work directory whole,
    /// as [`crate::spend::write`] does.
    fn whole(&self, rel: &str, text: &str) -> Result<(), String> {
        let (text, n) = self.scrubber.scrub(text);
        self.leaks.fetch_add(n, Ordering::SeqCst);
        crate::spend::write(&self.workdir.join(rel), &text)
    }

    /// Writes `value` as JSON, scrubbed, to `rel` under the work
    /// directory.
    fn json<T: Serialize>(&self, rel: &str, value: &T) -> Result<(), String> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| format!("encode {}: {e}", self.workdir.join(rel).display()))?;
        self.text(rel, &format!("{text}\n"))
    }
}

/// The flags that take a value.
const FLAGS: [&str; 17] = [
    "workdir",
    "parallel",
    "deadline",
    "head-sha",
    "only",
    "from",
    "max-cost-usd",
    "spent-before",
    "breaker-fraction",
    "summary",
    "answers",
    "previous",
    "round",
    "round-ancestor",
    "max-resumes",
    "credential",
    "sessions",
];

/// Reads `--name value` and `--name=value` pairs: the work directory,
/// required, the bound and the deadline, each a positive number, the
/// head commit, and the gap list and the earlier run, given together.
fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut workdir = None;
    let mut options = Options::default();
    let (mut head, mut only, mut from, mut summary, mut credential) =
        (None, None, None, None, None);
    let (mut answers, mut read_only, mut previous) = (None, false, None);
    let (mut round, mut ancestor, mut sessions) = (None, None, None);
    let mut max_resumes = stall::MAX_RESUMES;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let Some(flag) = arg.strip_prefix("--") else {
            return Err(format!("unexpected argument {arg:?}"));
        };
        if flag == "answers-read-only" {
            read_only = true;
            continue;
        }
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (flag, None),
        };
        if !FLAGS.contains(&name) {
            return Err(format!("unknown flag {arg:?}"));
        }
        let value = inline
            .or_else(|| args.next())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("--{name} needs a value"))?;
        match name {
            "workdir" => workdir = Some(value),
            "parallel" => options.parallel = positive(name, &value)?,
            "deadline" => options.deadline = Duration::from_secs(positive(name, &value)?),
            "head-sha" if run_id::is_commit(&value) => head = Some(value),
            "head-sha" => return Err(format!("--head-sha {value:?} is no commit id")),
            "only" => only = Some(value),
            "from" => from = Some(value),
            "max-cost-usd" => options.max_cost_usd = positive(name, &value)?,
            "spent-before" => options.spent_before = spent(name, &value)?,
            "breaker-fraction" => options.breaker = fraction(name, &value)?,
            "answers" => answers = Some(value),
            "previous" => previous = Some(value),
            "round" => round = Some(value),
            "round-ancestor" => ancestor = Some(yes_or_no(name, &value)?),
            "max-resumes" => max_resumes = positive(name, &value)?,
            "credential" => credential = Some(value),
            "sessions" => sessions = Some(value),
            _ => summary = Some(value),
        }
    }
    let workdir = workdir.ok_or("--workdir is required")?;
    let resume = match (only, from) {
        (Some(only), Some(from)) => Some((only, from)),
        (None, None) => None,
        _ => return Err("--only and --from are given together".to_owned()),
    };

    let round = match (round, ancestor) {
        (Some(file), Some(ancestor)) => Some(round::Prior { file, ancestor }),
        (None, None) => None,
        _ => return Err("--round and --round-ancestor are given together".to_owned()),
    };
    if read_only && answers.is_none() {
        return Err("--answers-read-only reads the store --answers names".to_owned());
    }

    Ok(Args {
        workdir,
        options,
        head,
        resume,
        summary,
        answers: answers.map(|dir| (dir, read_only)),
        previous,
        round,
        max_resumes,
        credential,
        sessions,
    })
}

/// `value`, flag `name`'s, as `yes` or `no`.
fn yes_or_no(name: &str, value: &str) -> Result<bool, String> {
    match value {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("--{name} {value:?} is neither yes nor no")),
    }
}

/// `value`, flag `name`'s, as a ratio above zero and at most one: `N/D`, or `N` alone for `N/1`.
fn fraction(name: &str, value: &str) -> Result<Fraction, String> {
    let (num, den) = value.split_once('/').unwrap_or((value, "1"));
    match (num.parse::<u64>(), den.parse::<u64>()) {
        (Ok(num), Ok(den)) if num > 0 && num <= den => Ok(Fraction { num, den }),
        _ => Err(format!(
            "--{name} {value:?} is no ratio above zero and at most one, as 1/3"
        )),
    }
}

/// `value`, flag `name`'s, as an amount of zero or more.
fn spent(name: &str, value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .ok_or_else(|| format!("--{name} {value:?} is no amount of zero or more"))
}

/// `value`, flag `name`'s, as a number above zero.
fn positive<T: std::str::FromStr + PartialOrd + Default>(
    name: &str,
    value: &str,
) -> Result<T, String> {
    value
        .parse()
        .ok()
        .filter(|n| *n > T::default())
        .ok_or_else(|| format!("--{name} {value:?} is not a number above zero"))
}

#[cfg(test)]
mod tests;
