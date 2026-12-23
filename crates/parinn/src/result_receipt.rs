//! `parinn result-receipt plan`, `make` and `check` (ENG-42, ENG-44).
//! `plan` names each check's planned command and starts none; `make`
//! signs, with the node's device key, each check's result from the
//! runs the node recorded, read from the home's store after the same
//! ingest as `parinn ingest --all`, which appends to the record what the
//! harness's transcripts hold; `check` holds a receipt to what the default branch lists, with no
//! network, no agent and no model, and audits and counts each refusal
//! and gap in the home's audit log (I6), the one thing it writes; the
//! action gives it a home of its own. `make` records no principal act.
//!
//! A planned check's result is bound to its commit's tree only as
//! REC-27's worktree matches before and after its tool call say
//! (LANE-05); otherwise it is `unbound` and signed as `claim` (ENG-42).

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use std::collections::BTreeMap;

use administration::AdminError;
use audit::entry::{Counter, Kind, Occurrence};
use key::KeyError;
use key::key_store::Entry;
use key::signing::{DeviceKey, PublicKey};
use record::digest::{Digest, Running};
use serde_json::Value;
use store::{Store, StoreError};

use crate::{Context, EXIT_FAILURE, EXIT_OK, EXIT_USAGE, hook_handlers};

mod between;
mod check;
mod check_events;
mod flags;
mod links;
pub(crate) mod list;
mod make;
pub(crate) mod planned;
mod receipt;
mod worktree_matches;

use check_events::CheckEvents;
use flags::Flags;
use list::{ListError, ListOfChecks};
use make::{CheckOnTree, MakeError};
use planned::{NotPlain, Planner};
use worktree_matches::{Recorded, Unbound};

const USAGE: &str = "usage: parinn result-receipt <plan|make|check> [flags]

  plan --checks FILE --script PATH --program PATH [--os-user NAME]
  make --checks FILE --commit SHA --tree SHA --script PATH --program PATH
       [--os-user NAME] [--follows RECEIPT_FILE]
       [--review-outcome FILE] [--reviewer-definitions FILE]
  check RECEIPT --checks FILE --keys FILE --executables FILE
       --commit SHA --tree SHA [--follows RECEIPT_FILE]
       [--reviewer-definitions FILE]
";

/// `parinn result-receipt`.
pub(crate) fn result_receipt(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let seams = Seams {
        executable: &own_executable_digest,
    };

    dispatch(args, ctx, &seams, stdout, stderr)
}

/// What `make` reads that a test stands in for.
struct Seams<'a> {
    /// The digest of the running executable.
    executable: &'a dyn Fn() -> io::Result<Digest>,
}

/// [`result_receipt`], with what `seams` stand in for.
fn dispatch(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    seams: &Seams,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let verb = args.next();
    let (allowed, positional): (&[&str], usize) = match verb.as_deref() {
        Some("plan") => (&["checks", "script", "program", "os-user"], 0),
        Some("make") => (
            &[
                "checks",
                "commit",
                "tree",
                "script",
                "program",
                "os-user",
                "follows",
                "review-outcome",
                "reviewer-definitions",
            ],
            0,
        ),
        Some("check") => (
            &[
                "checks",
                "keys",
                "executables",
                "commit",
                "tree",
                "follows",
                "reviewer-definitions",
            ],
            1,
        ),
        _ => {
            let _ = stderr.write_all(USAGE.as_bytes());
            return EXIT_USAGE;
        }
    };
    let verb = verb.unwrap_or_default();
    let flags = match Flags::parse(args, allowed, positional) {
        Ok(flags) => flags,
        Err(e) => {
            let _ = write!(stderr, "parinn result-receipt {verb}: {e}\n\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let outcome = match verb.as_str() {
        "plan" => plan(&flags, stdout),
        "make" => make_receipt(&flags, ctx, seams, stdout, stderr),
        _ => check_receipt(&flags, ctx, stdout, stderr),
    };

    match outcome {
        Ok(code) => code,
        Err(Failure::Usage(e)) => {
            let _ = writeln!(stderr, "parinn result-receipt {verb}: {e}");
            EXIT_USAGE
        }
        Err(e) => crate::failed(&format!("result-receipt {verb}"), &e, stderr),
    }
}

/// Why a command did not finish.
#[derive(Debug)]
enum Failure {
    /// The command line is wrong.
    Usage(String),
    Read {
        path: PathBuf,
        source: io::Error,
    },
    /// A line of a keys or executables file is not a hex digest.
    Entry {
        path: PathBuf,
        line: usize,
        source: Box<dyn std::error::Error>,
    },
    List(ListError),
    /// A check of the list has a name no planned command can hold.
    Plan(NotPlain),
    Make(MakeError),
    Home(AdminError),
    /// The home's store cannot be read.
    Store(StoreError),
    Key(KeyError),
    Executable(io::Error),
    Write(io::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(e) => f.write_str(e),
            Self::Read { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::Entry { path, line, source } => {
                write!(f, "{} line {line}: {source}", path.display())
            }
            Self::List(e) => write!(f, "{e}"),
            Self::Plan(e) => write!(f, "{e}"),
            Self::Make(e) => write!(f, "{e}"),
            Self::Home(e) => write!(f, "{e}"),
            Self::Store(e) => write!(f, "read the record: {e}"),
            Self::Key(e) => write!(f, "read the device key: {e}"),
            Self::Executable(e) => write!(f, "read the running executable: {e}"),
            Self::Write(e) => write!(f, "write the output: {e}"),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Entry { source, .. } => Some(source.as_ref()),
            Self::List(e) => Some(e),
            Self::Plan(e) => Some(e),
            Self::Make(e) => Some(e),
            Self::Home(e) => Some(e),
            Self::Store(e) => Some(e),
            Self::Key(e) => Some(e),
            Self::Executable(e) | Self::Write(e) => Some(e),
            Self::Usage(_) => None,
        }
    }
}

/// `parinn result-receipt plan --checks FILE --script PATH --program
/// PATH [--os-user NAME]`: each check with the one tool call that runs
/// it, as the OS user NAME when given. It starts none.
fn plan(flags: &Flags, stdout: &mut dyn Write) -> Result<u8, Failure> {
    let planner = planner(flags)?;
    let list = read_list(flags)?;

    print(
        stdout,
        &planned::plan(&list, &planner).map_err(Failure::Plan)?,
    )
}

/// The planner the flags name; a word that is not plain is a usage
/// error.
fn planner(flags: &Flags) -> Result<Planner<'_>, Failure> {
    Planner::new(
        flags.required("script")?,
        flags.required("checks")?,
        flags.required("program")?,
        flags.get("os-user"),
    )
    .map_err(|e| Failure::Usage(e.to_string()))
}

/// `parinn result-receipt make ...`. Each result signed as `claim`
/// because its tree is unbound is named on `stderr` by its check, with
/// why, to be run again, and audited and counted (ENG-42, I6).
fn make_receipt(
    flags: &Flags,
    ctx: &Context,
    seams: &Seams,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<u8, Failure> {
    let planner = planner(flags)?;
    let list = read_list(flags)?;
    let (commit, tree) = (flags.object("commit")?, flags.object("tree")?);
    let review = flags.get("review-outcome").map(read).transpose()?;
    let follows = flags.get("follows").map(read).transpose()?;
    let definitions = flags.get("reviewer-definitions").map(read).transpose()?;
    let executable = (seams.executable)().map_err(Failure::Executable)?;
    let home = ctx.home().map_err(Failure::Home)?;
    let ingested = ingest_first(ctx, stderr);
    let key =
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device()).map_err(Failure::Key)?;
    let commands = list
        .checks
        .iter()
        .map(|c| planner.command(c))
        .collect::<Result<Vec<_>, _>>()
        .map_err(Failure::Plan)?;
    let on = Commit { commit, tree };
    // Looked at before the record is read: one taken meanwhile is then
    // pending in the store.
    let waiting = hook_handlers::held_beside_waiting(&home);
    let lacking = match (ingested, waiting) {
        (false, _) => Some(Unbound::NotIngested),
        (true, true) => Some(Unbound::ObservationPending),
        (true, false) => None,
    };
    let found = match Store::open_read_only(&home.store()) {
        Ok(store) => found(&store, &key.public(), &list, &commands, on, lacking)?,
        Err(e @ (StoreError::Newer { .. } | StoreError::Older { .. })) => {
            return Err(Failure::Store(e));
        }
        Err(e) => unopened(ctx, stderr, &e),
    };
    report_left_out(ctx, stderr, &found);
    let found = found.checks;
    let signed = make::make(
        &key,
        &make::Inputs {
            list: &list,
            commit,
            tree,
            found: &found,
            review: review.as_deref(),
            reviewer_definitions: definitions.as_deref(),
            follows: follows.as_deref(),
            executable,
        },
    )
    .map_err(Failure::Make)?;
    if let Some(why) = signed.not_reused {
        crate::logged(
            "audit an earlier result receipt reused from never",
            ctx.audit(&why.occurrence()),
        );
    }
    report_unbound(ctx, stderr, &list, &found);

    print(stdout, &signed.receipt.to_value())
}

/// What `make` signs when the record's store will not open: no result,
/// so every check is a gap and nothing is claimed (ENG-42). It is named
/// on `stderr` and audited and counted (I6). A store of another schema
/// version is refused instead (ADM-05).
fn unopened(ctx: &Context, stderr: &mut dyn Write, e: &StoreError) -> Found {
    const WHY: &str = "the record's store could not be opened, so every check is a gap";
    let _ = writeln!(stderr, "parinn result-receipt make: {WHY}: {e}");
    crate::logged(
        "audit a result receipt's unopened store",
        ctx.audit(&Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::ResultReceiptRecordUnread,
            operation: make::OP,
            detail: WHY,
        }),
    );

    Found::default()
}

/// Audits and counts each result `found` left out as bound to another
/// commit's tree, by its check, each check left with no result because
/// only a run of a replaced device key ran it, which is also named on
/// `stderr`, and each part of the record it could not read (I6). An
/// audit that fails is logged (I9).
fn report_left_out(ctx: &Context, stderr: &mut dyn Write, found: &Found) {
    const REPLACED: &str =
        "its run was recorded under a replaced device key, so it answers no check";
    for check in &found.replaced_key {
        let _ = writeln!(
            stderr,
            "parinn result-receipt make: no result {check}: {REPLACED}; \
             parinn result-receipt plan gives its command"
        );
        crate::logged(
            "audit a result receipt's result of a replaced key's run",
            ctx.audit(&Occurrence::Keyed {
                kind: Kind::Dropped,
                counter: Counter::ResultReceiptRecordUnread,
                operation: make::OP,
                detail: REPLACED,
                key: check,
            }),
        );
    }
    for check in &found.other_tree {
        crate::logged(
            "audit a result receipt's result on another tree",
            ctx.audit(&Occurrence::Keyed {
                kind: Kind::Dropped,
                counter: Counter::ResultReceiptOtherTree,
                operation: make::OP,
                detail: "a result bound to another commit's tree is no result of this commit",
                key: check,
            }),
        );
    }
    for why in &found.unread {
        crate::logged(
            "audit a result receipt's unread record",
            ctx.audit(&Occurrence::Degraded {
                kind: Kind::Dropped,
                counter: Counter::ResultReceiptRecordUnread,
                operation: make::OP,
                detail: why,
            }),
        );
    }
}

/// Names on `stderr` each check of `list` whose result in `found` is
/// `unbound`, with why, for it to be run again, and audits and counts
/// it (REC-27, ENG-42, I6). Its planned command, repository text, is
/// never printed: `parinn result-receipt plan` gives it (I2). An audit
/// that fails is logged and changes no exit status (I9).
fn report_unbound(
    ctx: &Context,
    stderr: &mut dyn Write,
    list: &ListOfChecks,
    found: &BTreeMap<String, CheckOnTree>,
) {
    for check in &list.checks {
        let Some(Err(why)) = found.get(&check.name).map(|c| &c.tree) else {
            continue;
        };
        let names = why.names().map(|n| format!(" ({n})")).unwrap_or_default();
        let _ = writeln!(
            stderr,
            "parinn result-receipt make: unbound {}: {}{names}; \
             parinn result-receipt plan gives its command",
            check.name,
            why.detail()
        );
        crate::logged(
            "audit a result receipt's unbound result",
            ctx.audit(&why.occurrence(&check.name)),
        );
    }
}

/// Runs itself, starting no program, the ingest `parinn ingest --all`
/// runs, so the record `make` compares holds every transcript's tool
/// calls the harness wrote before `make` began (ENG-42, ENG-16): whether every
/// transcript was ingested. Its report is not printed; each failure is
/// named on `stderr`, and audited and counted as `parinn ingest` does.
fn ingest_first(ctx: &Context, stderr: &mut dyn Write) -> bool {
    let mut report = Vec::new();
    let all = std::iter::once("--all".to_owned());

    crate::ingest_command::ingest(all, ctx, &mut report, stderr) == EXIT_OK
}

/// Each check's result in the runs this node recorded, by name: among
/// every candidate of its planned command in `commands`, the one
/// [`make::choose`] lets stand on `on`'s tree, each bound to it only as
/// the record's worktree matches say (REC-27). One the record binds to
/// another commit's tree is no result of this commit, not even a claim;
/// a check no run ran has none. Every result is `unbound` for what the
/// record is already `lacking`, and while a hook observation waits in the
/// store outside the record, as the record may then lack a tool call
/// (ENG-42).
fn found(
    store: &Store,
    node_key: &PublicKey,
    list: &ListOfChecks,
    commands: &[String],
    on: Commit<'_>,
    lacking: Option<Unbound>,
) -> Result<Found, Failure> {
    let read = read_record(store, node_key, commands, &mut || {}).map_err(Failure::Store)?;
    let whole = lacking.or_else(|| read.pending.then_some(Unbound::ObservationPending));
    let binding = read.recorded.binding();
    let mut found = Found {
        unread: read.recorded.unread.clone(),
        ..Found::default()
    };
    for ((check, all), replaced) in list
        .checks
        .iter()
        .zip(read.candidates)
        .zip(read.replaced_key)
    {
        let (elsewhere, here): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|events| binding.elsewhere(events, on.commit, on.tree));
        if !elsewhere.is_empty() {
            found.other_tree.push(check.name.clone());
        }
        let on_tree = here.into_iter().map(|events| CheckOnTree {
            tree: whole
                .clone()
                .map_or_else(|| binding.tree(&events, on.commit, on.tree), Err),
            events,
        });
        match make::choose(on_tree, on.tree) {
            Some(chosen) => {
                found.checks.insert(check.name.clone(), chosen);
            }
            None if replaced => found.replaced_key.push(check.name.clone()),
            None => {}
        }
    }

    Ok(found)
}

/// What `make` found of each check, and what it left out.
#[derive(Debug, Default)]
struct Found {
    /// Each check's chosen result, by its name.
    checks: BTreeMap<String, CheckOnTree>,
    /// Each check whose result the record binds to another commit's
    /// tree, left out of the receipt.
    other_tree: Vec<String>,
    /// Each check with no result that a run of a replaced device key ran.
    replaced_key: Vec<String>,
    /// Why each part of the record that does not read was left out.
    unread: Vec<&'static str>,
}

/// What `make` reads of the record.
struct RecordRead {
    /// The candidates of each planned command, in the list's order.
    candidates: Vec<Vec<CheckEvents>>,
    /// Whether a run of a replaced device key ran each, in the same order.
    replaced_key: Vec<bool>,
    /// What binds them.
    recorded: Recorded,
    /// Whether a hook observation waits outside the record.
    pending: bool,
}

/// The candidates of each of `commands` in this node's own runs, what
/// binds them, and whether a hook observation waits outside the record,
/// read in one snapshot of the store, as the record
/// stood when the read began: a line or match another connection
/// appends meanwhile is never read beside what came before it (ENG-42).
/// `between` runs once the runs are listed, before their calls are
/// read.
fn read_record(
    store: &Store,
    node_key: &PublicKey,
    commands: &[String],
    between: &mut dyn FnMut(),
) -> Result<RecordRead, StoreError> {
    store.snapshot(|store| {
        let mut candidates = vec![Vec::new(); commands.len()];
        let mut replaced = vec![false; commands.len()];
        let mut calls = BTreeMap::new();
        let mut lines = links::Lines::default();
        let writers = check_events::run_writers(store, node_key)?;
        between();
        let bookkeeping = ingest::Bookkeeping::supported();
        let own = writers.own.into_iter().map(|w| (w, true));
        let replaced_key = writers.replaced_key.into_iter().map(|w| (w, false));
        for (writer, answers) in own.chain(replaced_key) {
            let found = check_events::writer_calls(store, writer, commands, &bookkeeping)?;
            for (i, events) in found.candidates.into_iter().enumerate() {
                if answers {
                    candidates[i].extend(events);
                } else {
                    replaced[i] |= !events.is_empty();
                }
            }
            calls.insert(writer, found.calls);
            if let Some(run) = found.run {
                lines.named.insert(writer, run);
            }
            lines.claims.insert(writer, found.claims);
            lines.continued.extend(found.continued);
            lines.unread.extend(std::iter::repeat_n(
                "a tool result's continuing agent id does not read",
                found.unread_continued,
            ));
            lines.unread.extend(std::iter::repeat_n(
                "a tool call or tool result line is no JSON object",
                found.unread,
            ));
        }
        let recorded = Recorded::read(store, node_key, calls, lines)?;
        let pending = store.has_pending_observation()?;

        Ok(RecordRead {
            candidates,
            replaced_key: replaced,
            recorded,
            pending,
        })
    })
}

/// The commit a receipt is made for, and its tree.
#[derive(Debug, Clone, Copy)]
struct Commit<'a> {
    commit: &'a str,
    tree: &'a str,
}

/// `parinn result-receipt check RECEIPT ...`: 0 with no refusal, gaps
/// or not, and 1 with one. Each refusal and gap is also named on
/// `stderr`, and audited and counted in the home's audit log (I6).
fn check_receipt(
    flags: &Flags,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<u8, Failure> {
    let list = read_list(flags)?;
    let (commit, tree) = (flags.object("commit")?, flags.object("tree")?);
    let keys = read_entries(flags.required("keys")?, PublicKey::from_hex)?;
    let executables = read_entries(flags.required("executables")?, Digest::from_hex)?;
    let follows = flags.get("follows").map(read).transpose()?;
    let definitions = flags.get("reviewer-definitions").map(read).transpose()?;
    let receipt = read_capped(flags.positional(0)?, receipt::MAX_SIZE)?;
    let report = check::check(&check::Inputs {
        receipt: &receipt,
        list: &list,
        keys: &keys,
        executables: &executables,
        commit,
        tree,
        reviewer_definitions: definitions.as_deref(),
        follows: follows.as_deref(),
    });
    for reason in &report.refusals {
        let _ = writeln!(
            stderr,
            "parinn result-receipt check: refused: {}",
            reason.reason()
        );
    }
    for gap in &report.gaps {
        let _ = writeln!(
            stderr,
            "parinn result-receipt check: gap {}: {}",
            gap.name,
            gap.why.reason()
        );
    }
    audit_report(ctx, &report);
    print(stdout, &report.to_value())?;

    Ok(if report.accepted() {
        EXIT_OK
    } else {
        EXIT_FAILURE
    })
}

/// Audits and counts each refusal and each gap of `report` (I6). An
/// audit that fails is logged and changes no exit status (I9).
fn audit_report(ctx: &Context, report: &check::Report) {
    for refusal in &report.refusals {
        crate::logged(
            "audit a result receipt's refusal",
            ctx.audit(&refusal.occurrence()),
        );
    }
    for gap in &report.gaps {
        crate::logged("audit a result receipt's gap", ctx.audit(&gap.occurrence()));
    }
}

/// Prints `value` as a line of JSON.
fn print(stdout: &mut dyn Write, value: &Value) -> Result<u8, Failure> {
    writeln!(stdout, "{value}").map_err(Failure::Write)?;

    Ok(EXIT_OK)
}

fn read_list(flags: &Flags) -> Result<ListOfChecks, Failure> {
    ListOfChecks::parse(&read(flags.required("checks")?)?).map_err(Failure::List)
}

fn read(path: &str) -> Result<Vec<u8>, Failure> {
    read_capped(path, usize::MAX >> 1)
}

/// The file at `path`, at most `cap` bytes and one more if it holds more.
fn read_capped(path: &str, cap: usize) -> Result<Vec<u8>, Failure> {
    let read = |path: &Path| -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1))
            .read_to_end(&mut bytes)?;

        Ok(bytes)
    };

    read(Path::new(path)).map_err(|source| Failure::Read {
        path: PathBuf::from(path),
        source,
    })
}

/// The entries of a file, one per line, empty lines and `#` lines aside.
fn read_entries<T, E: std::error::Error + 'static>(
    path: &str,
    parse: impl Fn(&str) -> Result<T, E>,
) -> Result<Vec<T>, Failure> {
    let bytes = read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line_text = line.trim();
        if line_text.is_empty() || line_text.starts_with('#') {
            continue;
        }
        out.push(parse(line_text).map_err(|e| Failure::Entry {
            path: PathBuf::from(path),
            line: i + 1,
            source: Box::new(e),
        })?);
    }

    Ok(out)
}

/// The SHA-256 of the running executable, read of itself (ENG-42).
fn own_executable_digest() -> io::Result<Digest> {
    digest_file(&std::env::current_exe()?)
}

/// The SHA-256 of the file at `path`.
fn digest_file(path: &Path) -> io::Result<Digest> {
    let mut file = File::open(path)?;
    let (mut running, mut buf) = (Running::default(), vec![0; 1 << 16]);
    loop {
        match file.read(&mut buf)? {
            0 => return Ok(running.digest()),
            n => running.update(&buf[..n]),
        }
    }
}

#[cfg(test)]
mod tests;
