//! The `coverage` command line: measure, print the table or one crate's
//! lines, and fail on a crate below its floor.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::Host;
use crate::lcov;
use crate::measure::{
    Part, Shard, build, measure, measure_crate, measure_layer, merge_layers, part_file_name,
};
use crate::plan::{Plan, TestLayer};
use crate::report::{missed_lines, row_of, shortfalls, table, tally, unit_line, unit_shortfall};
use crate::shape;

/// Every crate measured meets the floors it is held to.
pub const EXIT_OK: u8 = 0;
/// A crate is below a floor, or the measurement failed.
pub const EXIT_FAILURE: u8 = 1;
/// The command line is wrong.
pub const EXIT_USAGE: u8 = 2;

/// The directory the lcov files go to unless `--out` names another.
pub const OUT_DIR: &str = "target/coverage";

const USAGE: &str =
    "usage: coverage [--out DIR] [--layer NAME [--shard K/N [--prebuilt] | --others | --build]
                             | --crate NAME | --merge]

Runs cargo-llvm-cov once per test layer (unit, integration, e2e),
prints line coverage per crate and layer, writes each layer's lcov to
DIR (target/coverage by default), and fails when a crate is below a
floor in [workspace.metadata.coverage].

--layer NAME runs one layer alone and writes DIR/NAME.lcov, with no
table and no floors; --merge reads the layers written that way under
DIR and prints the table and the floors without running a test. CI
measures each layer in a job of its own, then merges them.

--shard K/N, for --layer unit, runs the unit tests of shard K of N of
the crates, every Nth by name, and writes DIR/unit-K-of-N.lcov; --merge
adds the N files up as unit.lcov and fails when one is missing.

--shard K/N, for --layer e2e, runs shard K of N of the scenarios and
writes DIR/e2e-K-of-N.lcov; --others runs the layer's targets beside
the scenario runner and writes DIR/e2e-others.lcov. --merge adds the N
files and the others up as e2e.lcov and fails when one is missing.

--build, for --layer e2e, builds the layer's targets afresh, runs no
test and writes no lcov. --prebuilt, for --shard K/N, runs the shard on
that build, which cargo brings up to date, instead of on a fresh one:
CI builds once and hands target/ to the job of each shard.

--crate NAME runs one crate's own unit tests alone, writes
DIR/crate-NAME.lcov, prints the lines they miss, and fails when the
crate is below its unit floor. It counts lines as --merge does, but
CI's unit layer also counts the ones another crate's unit tests run.
scripts/ci-local.sh runs it on each crate a change touches.";

/// What one run does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    /// Every layer, then the table and the floors.
    Measure,
    /// One layer's lcov, nothing else; of the end-to-end layer, one
    /// shard's or its others' when the part says so.
    Layer(TestLayer, Part),
    /// The end-to-end layer's targets built, no test run.
    Build,
    /// One crate's lcov from its own unit tests, its lines and its unit
    /// floor.
    Crate(String),
    /// The table and the floors from the lcov files already written.
    Merge,
}

/// The flags that say what to do with the end-to-end layer.
#[derive(Debug, Default)]
struct EndToEndFlags {
    shard: Option<Shard>,
    others: bool,
    build: bool,
    prebuilt: bool,
}

impl EndToEndFlags {
    /// `mode` narrowed to what the flags ask of the end-to-end layer, or
    /// as it is when there are none.
    fn narrow(self, mode: Mode) -> Result<Mode, String> {
        if self.build && (self.shard.is_some() || self.others || self.prebuilt) {
            return Err("--build goes without --shard, --others and --prebuilt".to_owned());
        }
        if self.prebuilt && self.shard.is_none() {
            return Err("--prebuilt goes with --shard".to_owned());
        }
        if let (Mode::Layer(TestLayer::Unit, _), Some(shard)) = (&mode, self.shard)
            && !self.others
            && !self.prebuilt
        {
            return Ok(Mode::Layer(TestLayer::Unit, Part::Shard(shard)));
        }
        let layer = |part| Mode::Layer(TestLayer::EndToEnd, part);
        let (narrowed, flag) = match (self.shard, self.others) {
            (Some(_), true) => {
                return Err("--shard and --others are one or the other".to_owned());
            }
            (Some(shard), false) if self.prebuilt => (layer(Part::Prebuilt(shard)), "--shard"),
            (Some(shard), false) => (layer(Part::Shard(shard)), "--shard"),
            (None, true) => (layer(Part::Others), "--others"),
            (None, false) if self.build => (Mode::Build, "--build"),
            (None, false) => return Ok(mode),
        };

        match mode {
            Mode::Layer(TestLayer::EndToEnd, _) => Ok(narrowed),
            _ if flag == "--shard" && !self.prebuilt => {
                Err("--shard goes with --layer unit or e2e".to_owned())
            }
            _ if flag == "--shard" => Err("--prebuilt goes with --layer e2e".to_owned()),
            _ => Err(format!("{flag} goes with --layer e2e")),
        }
    }
}

/// Runs the command on `args` and returns its exit code. It is `main`
/// without the process: `host` runs cargo and writes files, and
/// `summary`, when set, is a Markdown file the table is appended to,
/// as GitHub's `$GITHUB_STEP_SUMMARY` is. `nested` says the process
/// runs inside a measurement, where it refuses to start another.
pub fn run(
    args: impl IntoIterator<Item = String>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    host: &dyn Host,
    summary: Option<&Path>,
    nested: bool,
) -> u8 {
    let (out, mode) = match parse_args(args) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => {
            let _ = writeln!(stdout, "{USAGE}");
            return EXIT_OK;
        }
        Err(msg) => {
            let _ = writeln!(stderr, "coverage: {msg}\n{USAGE}");
            return EXIT_USAGE;
        }
    };

    if nested {
        let _ = writeln!(
            stderr,
            "coverage: already inside a measurement ({}); refusing to recurse",
            crate::MEASURING
        );
        return EXIT_USAGE;
    }

    match report(host, &out, mode, summary) {
        Ok((table, shortfalls)) => {
            let _ = write!(stdout, "{table}");
            for s in &shortfalls {
                let _ = writeln!(stderr, "{s}");
            }
            if shortfalls.is_empty() {
                EXIT_OK
            } else {
                EXIT_FAILURE
            }
        }
        Err(msg) => {
            let _ = writeln!(stderr, "coverage: {msg}");
            EXIT_FAILURE
        }
    }
}

/// Reads `--out DIR` and the mode; `None` asks for the usage.
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<(PathBuf, Mode)>, String> {
    let mut out = PathBuf::from(OUT_DIR);
    let mut mode = Mode::Measure;
    let mut flags = EndToEndFlags::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_owned())),
            None => (arg.as_str(), None),
        };
        match flag {
            "-h" | "--help" => return Ok(None),
            "--out" => {
                out = value
                    .or_else(|| args.next())
                    .map(PathBuf::from)
                    .ok_or("--out needs a directory")?;
            }
            "--layer" => {
                let name = value
                    .or_else(|| args.next())
                    .ok_or("--layer needs a name: unit, integration or e2e")?;
                let layer = TestLayer::from_name(&name)
                    .ok_or_else(|| format!("no test layer {name:?}: unit, integration or e2e"))?;
                mode = set_mode(mode, Mode::Layer(layer, Part::Whole))?;
            }
            "--crate" => {
                let name = value
                    .or_else(|| args.next())
                    .ok_or("--crate needs the name of a workspace crate")?;
                mode = set_mode(mode, Mode::Crate(name))?;
            }
            "--shard" => {
                let text = value
                    .or_else(|| args.next())
                    .ok_or("--shard needs K/N, such as 1/4")?;
                flags.shard = Some(text.parse::<Shard>()?);
            }
            "--others" => flags.others = true,
            "--build" => flags.build = true,
            "--prebuilt" => flags.prebuilt = true,
            "--merge" => mode = set_mode(mode, Mode::Merge)?,
            _ => return Err(format!("unexpected argument {arg:?}")),
        }
    }

    Ok(Some((out, flags.narrow(mode)?)))
}

/// `wanted` in place of `Measure`; a second mode is refused.
fn set_mode(current: Mode, wanted: Mode) -> Result<Mode, String> {
    match current {
        Mode::Measure => Ok(wanted),
        _ => Err("--layer, --crate and --merge are one or the other, once".to_owned()),
    }
}

/// Measures, or merges, and returns the table and the shortfalls; for
/// one layer, what it wrote or built and no shortfall; for one crate, what
/// [`report_crate`] does.
fn report(
    host: &dyn Host,
    out: &Path,
    mode: Mode,
    summary: Option<&Path>,
) -> Result<(String, Vec<String>), String> {
    let metadata = host.cargo_output(
        &["metadata", "--format-version", "1", "--no-deps", "--locked"].map(str::to_owned),
    )?;
    let plan = Plan::from_metadata(&metadata)?;
    let layers = match mode {
        Mode::Measure => measure(host, &plan, out)?,
        Mode::Merge => merge_layers(host, out)?,
        Mode::Layer(layer, part) => {
            let name = part_file_name(layer, part);
            let line = match measure_layer(host, &plan, layer, part, out)? {
                Some(_) => format!("wrote {}\n", out.join(name).display()),
                None => format!("no {layer} tests to measure\n"),
            };
            return Ok((line, Vec::new()));
        }
        Mode::Build => {
            build(host, &plan)?;
            let line = "built every e2e test target and ran no test\n";
            return Ok((line.to_owned(), Vec::new()));
        }
        Mode::Crate(name) => return report_crate(host, &plan, &name, out),
    };
    let all = lcov::merge(layers.iter().map(|(_, lines)| lines));
    let rows = tally(&plan, &layers, &all);
    let mut sources = Vec::new();
    for krate in &plan.crates {
        sources.extend(host.sources(&krate.dir)?);
    }
    let shape = shape::count(
        &plan,
        &sources,
        host.bound_scenarios(&plan.root.join("features"))?,
    );
    let table = format!("{}\n{}\n", table(&rows), shape.line());
    if let Some(summary) = summary {
        host.append(
            summary,
            &format!("## Line coverage per test layer\n\n{table}\n"),
        )?;
    }
    let mut problems = shortfalls(&plan, &rows);
    problems.extend(shape.inverted().filter(|_| plan.pyramid));

    Ok((table, problems))
}

/// Measures the crate `name` by its own unit tests, and returns how many
/// of its lines they run, the lines they miss, and the shortfall when it
/// is below its unit floor. A report that lists no line of the crate is
/// an error: counted as 0 of 0 lines, a lost report would meet the unit
/// floor (I6).
fn report_crate(
    host: &dyn Host,
    plan: &Plan,
    name: &str,
    out: &Path,
) -> Result<(String, Vec<String>), String> {
    let layers = [(TestLayer::Unit, measure_crate(host, plan, name, out)?)];
    let [(_, unit)] = &layers;
    let row = row_of(tally(plan, &layers, unit), name).ok_or_else(|| {
        format!("the lcov report lists no line of {name:?}, so its unit floor was not checked")
    })?;
    let text = format!("{}\n{}", unit_line(&row), missed_lines(plan, name, unit));

    Ok((text, unit_shortfall(plan, &row).into_iter().collect()))
}

#[cfg(test)]
mod tests;
