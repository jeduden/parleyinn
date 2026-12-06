//! The review's token-usage report: what each agent's run used and
//! cost, read from the run logs `review/logs/` keeps, as
//! `review/usage/usage.json`, the data, and `review/usage/report.html`,
//! one self-contained page over it, with no script and no network. The
//! result event's `modelUsage` is the source of truth for tokens and
//! cost; the bytes each agent was handed and the files it read are
//! counted beside them, so a review's cost can be set against what it was
//! given. Given the previous review's `usage.json` the page compares the
//! two reviews.
//!
//! It only reports. `review-run usage` runs after the review, whatever
//! the review's end, and a failure of its own is a warning the workflow
//! counts, never a failed review (I6, I9).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::ops::Add;
use std::path::Path;

use review_eval::credential;
use review_eval::secret::Scrubber;
use serde::{Deserialize, Serialize};

use crate::cli::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};
use crate::controls::PULL_REQUEST_COST_USD;

mod duplication;
mod gather;
mod html;

pub use duplication::{BundleUse, Duplication, Repeated};

/// How to call it.
pub const USAGE: &str = "usage: review-run usage --workdir DIR --out DIR [--previous USAGE_JSON] [--previous-missing REASON] [--spent-before USD] [--credential DIR]";
/// The exit code of a report that held a form of the Claude token: the
/// files are written, redacted, and the review's job fails (ENG-28).
pub const EXIT_LEAK: u8 = 3;
/// The most characters of an agent-chosen text a note quotes.
pub const NOTE_TEXT_CHARS: usize = 120;
/// Where, under the work directory, the report is written by default.
pub const OUT: &str = "review/usage";
/// The data file, under the output directory.
pub const DATA: &str = "usage.json";
/// The page, under the output directory.
pub const PAGE: &str = "report.html";
/// The most bytes a previous report's data may hold.
pub const MAX_PREVIOUS_BYTES: u64 = 16 << 20;

/// One value per token class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Classes<T> {
    pub fresh_input: T,
    pub cache_write_5m: T,
    pub cache_write_1h: T,
    pub cache_read: T,
    pub output: T,
}

impl<T: Copy + Add<Output = T> + Default> Classes<T> {
    /// The classes' names and values, in the order the page draws them.
    #[must_use]
    pub fn list(&self) -> [(&'static str, T); 5] {
        [
            ("fresh input", self.fresh_input),
            ("cache write 5m", self.cache_write_5m),
            ("cache write 1h", self.cache_write_1h),
            ("cache read", self.cache_read),
            ("output", self.output),
        ]
    }

    /// Every class added.
    #[must_use]
    pub fn total(&self) -> T {
        self.list()
            .iter()
            .fold(T::default(), |sum, (_, v)| sum + *v)
    }

    /// Class by class, `self` and `other` added.
    #[must_use]
    pub fn plus(&self, other: &Self) -> Self {
        Self {
            fresh_input: self.fresh_input + other.fresh_input,
            cache_write_5m: self.cache_write_5m + other.cache_write_5m,
            cache_write_1h: self.cache_write_1h + other.cache_write_1h,
            cache_read: self.cache_read + other.cache_read,
            output: self.output + other.output,
        }
    }
}

/// One model's usage over a run, or over the review.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelUse {
    pub model: String,
    /// The model calls the stream showed.
    pub calls: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_creation_ephemeral_5m_input_tokens: u64,
    pub cache_creation_ephemeral_1h_input_tokens: u64,
    pub cost_usd: f64,
    /// `cost_usd` shared out over the token classes by their price
    /// ratios, as [`ModelUse::class_cost`] says.
    pub class_cost: Classes<f64>,
}

/// What an agent was handed, in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Handed {
    /// Its `review/context/<name>.md`.
    pub context_bytes: u64,
    /// Its diff, whole or its part's.
    pub diff_bytes: u64,
    /// `review/bundle.md`, for a generalist.
    pub bundle_bytes: u64,
    /// The specialists' reports it read.
    pub reports_bytes: u64,
}

impl Handed {
    /// Every byte it was handed.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.context_bytes + self.diff_bytes + self.bundle_bytes + self.reports_bytes
    }
}

/// One file an agent read or searched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileUse {
    pub path: String,
    /// `read` for a Read call, `search` for a Grep or Glob.
    pub tool: String,
    pub count: u64,
    /// The file's size in the work directory; 0 for a path outside it,
    /// a directory or one that is gone.
    pub bytes: u64,
}

/// One run of an agent, one log.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunUse {
    pub agent: String,
    /// `specialist`, `generalist` or `consultant`.
    pub tier: String,
    pub part: Option<usize>,
    /// `final`, or `first` or `second` for an attempt a later one
    /// replaced or followed.
    pub attempt: String,
    /// The model the main thread's first call ran on.
    pub model: String,
    pub turns: usize,
    pub duration_ms: u64,
    /// The result's subtype, or `none` for a log without a result.
    pub outcome: String,
    pub cost_usd: f64,
    pub models: Vec<ModelUse>,
    pub handed: Handed,
    pub files: Vec<FileUse>,
}

/// The runs of one tier.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TierUse {
    pub tier: String,
    pub runs: usize,
    pub cost_usd: f64,
    pub tokens: Classes<u64>,
    pub class_cost: Classes<f64>,
}

/// The report's data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    /// What a pull request's reviews may cost, in US dollars.
    pub cap_usd: f64,
    /// What the pull request's earlier reviews spent.
    pub spent_before_usd: f64,
    /// What this review's runs cost, the results' own totals added.
    pub total_cost_usd: f64,
    /// How many agents ran, a run in parts or attempts counted once.
    pub agents_run: usize,
    /// From the first run's start to the last one's end; none when the
    /// run list is not there.
    pub wall_ms: Option<u64>,
    /// The runs' durations added.
    pub agent_ms: u64,
    pub tokens: Classes<u64>,
    pub class_cost: Classes<f64>,
    pub tiers: Vec<TierUse>,
    pub models: Vec<ModelUse>,
    /// Every run, the dearest first.
    pub runs: Vec<RunUse>,
    pub duplication: Duplication,
    /// Everything the report could not read, each a counted failure.
    pub notes: Vec<String>,
}

/// The price of a token of each class, as a multiple of a fresh input
/// token's: the published ratios of the API's prices. The page shares a
/// model's reported cost over its classes by them, so the shares add to
/// the cost the result reported, and no price is kept here.
const WEIGHTS: Classes<f64> = Classes {
    fresh_input: 1.0,
    cache_write_5m: 1.25,
    cache_write_1h: 2.0,
    cache_read: 0.1,
    output: 5.0,
};

impl ModelUse {
    /// The tokens by class: cache writes with no split by lifetime
    /// count as five-minute writes.
    #[must_use]
    pub fn tokens(&self) -> Classes<u64> {
        let split = self.cache_creation_ephemeral_5m_input_tokens
            + self.cache_creation_ephemeral_1h_input_tokens;
        let five = if split == 0 {
            self.cache_creation_input_tokens
        } else {
            self.cache_creation_ephemeral_5m_input_tokens
        };
        Classes {
            fresh_input: self.input_tokens,
            cache_write_5m: five,
            cache_write_1h: self.cache_creation_ephemeral_1h_input_tokens,
            cache_read: self.cache_read_input_tokens,
            output: self.output_tokens,
        }
    }

    /// `cost_usd` shared out over the classes in proportion to tokens
    /// times price ratio; all zero when no token has a price.
    #[must_use]
    pub fn share_cost(&self) -> Classes<f64> {
        let tokens = self.tokens();
        let weighted: Vec<f64> = tokens
            .list()
            .iter()
            .zip(WEIGHTS.list())
            .map(|((_, t), (_, w))| to_f64(*t) * w)
            .collect();
        let sum: f64 = weighted.iter().sum();
        let part = |at: usize| {
            if sum > 0.0 {
                self.cost_usd * weighted[at] / sum
            } else {
                0.0
            }
        };
        Classes {
            fresh_input: part(0),
            cache_write_5m: part(1),
            cache_write_1h: part(2),
            cache_read: part(3),
            output: part(4),
        }
    }

    /// `other`'s usage added to this model's.
    fn add(&mut self, other: &Self) {
        self.calls += other.calls;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_input_tokens += other.cache_read_input_tokens;
        self.cache_creation_input_tokens += other.cache_creation_input_tokens;
        self.cache_creation_ephemeral_5m_input_tokens +=
            other.cache_creation_ephemeral_5m_input_tokens;
        self.cache_creation_ephemeral_1h_input_tokens +=
            other.cache_creation_ephemeral_1h_input_tokens;
        self.cost_usd += other.cost_usd;
        self.class_cost = self.class_cost.plus(&other.class_cost);
    }
}

/// A token count as a float, for shares: counts stay far below 2^52.
#[must_use]
pub fn to_f64(n: u64) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "counts stay far below 2^52")]
    let f = n as f64;
    f
}

impl RunUse {
    /// The run's tokens by class, over its models.
    #[must_use]
    pub fn tokens(&self) -> Classes<u64> {
        self.models
            .iter()
            .fold(Classes::default(), |sum, m| sum.plus(&m.tokens()))
    }
}

/// The names a directory listing gave, in listing order; an entry that
/// did not list or a name that is not text is a note naming `dir`, so
/// no file is left out unsaid (I6).
fn names(
    entries: impl Iterator<Item = io::Result<OsString>>,
    dir: &str,
    notes: &mut Vec<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for entry in entries {
        match entry.map(OsString::into_string) {
            Ok(Ok(name)) => out.push(name),
            Ok(Err(name)) => notes.push(format!("{dir} holds a name that is not text: {name:?}")),
            Err(e) => notes.push(format!("list {dir}: an entry did not list: {e}")),
        }
    }

    out
}

/// Reads the review under `workdir` into a report; every file that does
/// not read is a note, never left out unsaid (I6).
#[must_use]
pub fn collect(workdir: &Path, spent_before: f64) -> Report {
    let mut notes = Vec::new();
    let mut runs = gather::runs(workdir, &mut notes);
    runs.sort_by(|a, b| {
        b.cost_usd
            .total_cmp(&a.cost_usd)
            .then_with(|| (&a.agent, a.part, &a.attempt).cmp(&(&b.agent, b.part, &b.attempt)))
    });
    let duplication = duplication::measure(workdir, &runs, &mut notes);
    let wall_ms = gather::wall_ms(workdir, &mut notes);
    summarize(runs, duplication, spent_before, wall_ms, notes)
}

/// The report over `runs`: totals, tiers and models.
fn summarize(
    runs: Vec<RunUse>,
    duplication: Duplication,
    spent_before: f64,
    wall_ms: Option<u64>,
    notes: Vec<String>,
) -> Report {
    let mut models: BTreeMap<String, ModelUse> = BTreeMap::new();
    let mut tiers: BTreeMap<String, TierUse> = BTreeMap::new();
    for run in &runs {
        let tier = tiers.entry(run.tier.clone()).or_default();
        tier.tier.clone_from(&run.tier);
        tier.runs += 1;
        tier.cost_usd += run.cost_usd;
        for m in &run.models {
            tier.tokens = tier.tokens.plus(&m.tokens());
            tier.class_cost = tier.class_cost.plus(&m.class_cost);
            let total = models.entry(m.model.clone()).or_default();
            total.model.clone_from(&m.model);
            total.add(m);
        }
    }
    let tiers: Vec<TierUse> = tiers.into_values().collect();
    let agents: std::collections::BTreeSet<&str> = runs.iter().map(|r| r.agent.as_str()).collect();
    let mut models: Vec<ModelUse> = models.into_values().collect();
    models.sort_by(|a, b| {
        b.cost_usd
            .total_cmp(&a.cost_usd)
            .then_with(|| a.model.cmp(&b.model))
    });
    Report {
        cap_usd: PULL_REQUEST_COST_USD,
        spent_before_usd: spent_before,
        total_cost_usd: runs.iter().map(|r| r.cost_usd).sum(),
        agents_run: agents.len(),
        wall_ms,
        agent_ms: runs.iter().map(|r| r.duration_ms).sum(),
        tokens: tiers
            .iter()
            .fold(Classes::default(), |s, t| s.plus(&t.tokens)),
        class_cost: tiers
            .iter()
            .fold(Classes::default(), |s, t| s.plus(&t.class_cost)),
        tiers,
        models,
        runs,
        duplication,
        notes,
    }
}

/// The arguments after `usage` when `args`, past the job summary's
/// flag the executable adds first, name the `usage` command.
#[must_use]
pub fn subcommand(args: &[String]) -> Option<Vec<String>> {
    let mut rest = args.iter().skip_while(|a| a.starts_with("--summary="));
    (rest.next().map(String::as_str) == Some("usage")).then(|| rest.cloned().collect())
}

/// What the command line asked for.
#[derive(Debug, Default, PartialEq)]
struct Asked {
    workdir: String,
    out: String,
    previous: Option<String>,
    /// Why the previous report could not be fetched, when it could not.
    previous_missing: Option<String>,
    spent_before: f64,
    /// The directory the Claude token was staged in, when given.
    credential: Option<String>,
}

/// Reads `--workdir`, `--out`, `--previous`, `--previous-missing`,
/// `--spent-before` and `--credential`.
fn parse(args: &[String]) -> Result<Asked, String> {
    let mut asked = Asked::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--workdir" => asked.workdir.clone_from(value),
            "--out" => asked.out.clone_from(value),
            "--previous" => asked.previous = Some(value.clone()),
            "--previous-missing" => asked.previous_missing = Some(value.clone()),
            "--credential" => asked.credential = Some(value.clone()),
            "--spent-before" => {
                asked.spent_before = value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| format!("--spent-before {value:?} is no amount"))?;
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    if asked.workdir.is_empty() || asked.out.is_empty() {
        return Err("usage needs --workdir and --out".to_owned());
    }

    Ok(asked)
}

/// The previous review's report, read from `path`.
///
/// # Errors
///
/// Fails when the file is too large or does not read as a report.
pub fn read_previous(path: &str) -> Result<Report, String> {
    let size = fs::metadata(path)
        .map_err(|e| format!("read {path}: {e}"))?
        .len();
    if size > MAX_PREVIOUS_BYTES {
        return Err(format!(
            "{path} is {size} bytes, past the {MAX_PREVIOUS_BYTES} read"
        ));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;

    serde_json::from_str(&text).map_err(|e| format!("{path} does not read as a usage report: {e}"))
}

/// `text` quoted for a note: an agent chose it, so it is escaped, as a
/// debug string is, and cut at [`NOTE_TEXT_CHARS`] characters.
#[must_use]
pub fn quoted(text: &str) -> String {
    let mut cut: String = text.chars().take(NOTE_TEXT_CHARS).collect();
    let more = text.chars().nth(NOTE_TEXT_CHARS).is_some();
    cut = format!("{cut:?}");
    if more {
        cut.insert_str(cut.len() - 1, "...");
    }

    cut
}

/// Writes the data and the page under `out`, each scrubbed first by
/// `scrubber` when given, and answers how many forms of the token it
/// replaced (ENG-28).
///
/// # Errors
///
/// Fails when the directory or either file cannot be written.
pub fn write(
    out: &Path,
    report: &Report,
    previous: Option<&Report>,
    scrubber: Option<&Scrubber>,
) -> Result<usize, String> {
    fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let data = serde_json::to_string_pretty(report).map_err(|e| format!("encode: {e}"))?;
    let mut found = 0;
    let mut put = |name: &str, text: String| {
        let (text, n) = scrubbed(scrubber, &text);
        found += n;
        let path = out.join(name);
        fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))
    };
    put(DATA, format!("{data}\n"))?;
    put(PAGE, html::render(report, previous))?;

    Ok(found)
}

/// `text` scrubbed by `scrubber`, when there is one, and how many forms
/// of the token it held.
fn scrubbed(scrubber: Option<&Scrubber>, text: &str) -> (String, usize) {
    scrubber.map_or_else(|| (text.to_owned(), 0), |s| s.scrub(text))
}

/// The scrubber for the token staged under `dir`, when given; key-shaped
/// texts the work directory's tree holds are the tree's own and no leak.
///
/// # Errors
///
/// Fails when the credential does not resolve or read, its token is too
/// short for the scrub to match, or the work directory does not read.
fn guard(asked: &Asked) -> Result<Option<Scrubber>, String> {
    let Some(dir) = asked.credential.as_deref() else {
        return Ok(None);
    };
    let located = credential::locate(Path::new(dir))?;
    let token = credential::read(&located)?;
    let theirs = review_eval::secret::shaped_under(Path::new(&asked.workdir), Some(&located))?;

    Ok(Some(Scrubber::guarded(&[&token])?.sparing(theirs)))
}

/// Runs `usage` with `args`, the arguments after it, and returns its
/// exit code. A previous report that does not read is a note on the
/// page and a warning, never a failure. Given `--credential`, every
/// text it prints or writes is scrubbed of the token first, and a form
/// found ends it in [`EXIT_LEAK`] (ENG-28, I6).
pub fn run(args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let asked = match parse(args) {
        Ok(asked) => asked,
        Err(msg) => {
            let _ = writeln!(stderr, "review-run usage: {msg}\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    // Fails closed, never naming the token: nothing is printed raw.
    let scrubber = match guard(&asked) {
        Ok(scrubber) => scrubber,
        Err(e) => {
            let _ = writeln!(stderr, "review-run usage: {e}");
            return EXIT_FAILURE;
        }
    };
    let mut report = collect(Path::new(&asked.workdir), asked.spent_before);
    if let Some(why) = &asked.previous_missing {
        report
            .notes
            .push(format!("previous report not fetched: {why}"));
    }
    let previous = asked
        .previous
        .as_deref()
        .and_then(|path| match read_previous(path) {
            Ok(previous) => Some(previous),
            Err(e) => {
                report.notes.push(format!("no comparison: {e}"));
                None
            }
        });
    let mut found = 0;
    for note in &mut report.notes {
        let (clean, n) = scrubbed(scrubber.as_ref(), note);
        found += n;
        *note = clean;
        let _ = writeln!(stderr, "review-run usage: {note}");
    }
    match write(
        Path::new(&asked.out),
        &report,
        previous.as_ref(),
        scrubber.as_ref(),
    ) {
        Ok(more) => {
            found += more;
            let _ = writeln!(
                stdout,
                "usage_cost={:.4}\nusage_notes={}",
                report.total_cost_usd,
                report.notes.len()
            );
            if found > 0 {
                let _ = writeln!(
                    stderr,
                    "review-run usage: the report held the Claude token: {found} redacted; revoke and rotate it"
                );
                return EXIT_LEAK;
            }
            EXIT_OK
        }
        Err(e) => {
            let (e, _) = scrubbed(scrubber.as_ref(), &e);
            let _ = writeln!(stderr, "review-run usage: {e}");
            EXIT_FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
