//! `parinn result-receipt plan`, `make` and `check` (ENG-42, ENG-44):
//! the first cut of the result receipt. `plan` reads the list of checks
//! and starts none; `make` signs the results the editing run recorded
//! with the node's device key; `check` holds a receipt to what the
//! default branch lists, with no network, no agent and no model. `make`
//! records no principal act, and `check` opens no home.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use administration::AdminError;
use key::KeyError;
use key::key_store::Entry;
use key::signing::{DeviceKey, PublicKey};
use record::digest::{Digest, Running};
use serde_json::Value;

use crate::{Context, EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

mod check;
mod flags;
mod list;
mod make;
mod planned;
mod receipt;

use flags::Flags;
use list::{CheckList, ListError};
use make::MakeError;
use planned::{NotPlain, Planner};

const USAGE: &str = "usage: parinn result-receipt <plan|make|check> [flags]

  plan --checks FILE --script PATH --run COMMAND
  make --checks FILE --commit SHA --tree SHA --results FILE
       [--follows RECEIPT_FILE] [--review-outcome FILE]
       [--reviewer-definitions FILE]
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
    dispatch(args, ctx, &own_executable_digest, stdout, stderr)
}

/// [`result_receipt`], the digest of the running executable read by
/// `executable`, which a test stands in for.
fn dispatch(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    executable: &dyn Fn() -> io::Result<Digest>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let verb = args.next();
    let (allowed, positional): (&[&str], usize) = match verb.as_deref() {
        Some("plan") => (&["checks", "script", "run"], 0),
        Some("make") => (
            &[
                "checks",
                "commit",
                "tree",
                "results",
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
        "make" => make_receipt(&flags, ctx, executable, stdout),
        _ => check_receipt(&flags, stdout, stderr),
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
            Self::Key(e) => Some(e),
            Self::Executable(e) | Self::Write(e) => Some(e),
            Self::Usage(_) => None,
        }
    }
}

/// `parinn result-receipt plan --checks FILE --script PATH --run
/// COMMAND`: each check with the one tool call that runs it. It starts
/// none.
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
        flags.required("run")?,
    )
    .map_err(|e| Failure::Usage(e.to_string()))
}

/// `parinn result-receipt make ...`.
fn make_receipt(
    flags: &Flags,
    ctx: &Context,
    executable: &dyn Fn() -> io::Result<Digest>,
    stdout: &mut dyn Write,
) -> Result<u8, Failure> {
    let list = read_list(flags)?;
    let (commit, tree) = (flags.object("commit")?, flags.object("tree")?);
    let results = make::parse_results(&read(flags.required("results")?)?).map_err(Failure::Make)?;
    let review = flags.get("review-outcome").map(read).transpose()?;
    let follows = flags.get("follows").map(read).transpose()?;
    let definitions = flags.get("reviewer-definitions").map(read).transpose()?;
    let executable = executable().map_err(Failure::Executable)?;
    let home = ctx.home().map_err(Failure::Home)?;
    let key =
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device()).map_err(Failure::Key)?;
    let receipt = make::make(
        &key,
        &make::Inputs {
            list: &list,
            commit,
            tree,
            results: &results,
            review: review.as_deref(),
            reviewer_definitions: definitions.as_deref(),
            follows: follows.as_deref(),
            executable,
        },
    )
    .map_err(Failure::Make)?;

    print(stdout, &receipt.to_value())
}

/// `parinn result-receipt check RECEIPT ...`: 0 with no refusal, gaps
/// or not, and 1 with one. Each refusal and gap is also named on
/// `stderr` (I6).
fn check_receipt(
    flags: &Flags,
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
        let _ = writeln!(stderr, "parinn result-receipt check: refused: {reason}");
    }
    for gap in &report.gaps {
        let _ = writeln!(
            stderr,
            "parinn result-receipt check: gap {}: {}",
            gap.name, gap.reason
        );
    }
    print(stdout, &report.to_value())?;

    Ok(if report.accepted() {
        EXIT_OK
    } else {
        EXIT_FAILURE
    })
}

/// Prints `value` as a line of JSON.
fn print(stdout: &mut dyn Write, value: &Value) -> Result<u8, Failure> {
    writeln!(stdout, "{value}").map_err(Failure::Write)?;

    Ok(EXIT_OK)
}

fn read_list(flags: &Flags) -> Result<CheckList, Failure> {
    CheckList::parse(&read(flags.required("checks")?)?).map_err(Failure::List)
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
