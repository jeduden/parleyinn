//! Line coverage per crate and per test layer, as a table, that of one
//! crate's unit tests with the lines they miss, and the floors a crate
//! falls short of.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::lcov::Lines;
use crate::plan::{Plan, TestLayer};

/// One crate's lines and how many of them each test layer, and all of
/// them together, ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub lines: usize,
    /// The lines outside the crate's entry points: what the unit and
    /// integration test layers are measured against.
    pub own_lines: usize,
    /// Lines run, in the order of [`TestLayer::ALL`].
    pub by_layer: [usize; 3],
    pub all: usize,
}

/// Counts, per crate of `plan`, the lines `all` instruments and the
/// ones each test layer ran. A file outside every crate is passed by.
#[must_use]
pub fn tally(plan: &Plan, layers: &[(TestLayer, Lines)], all: &Lines) -> Vec<Row> {
    let mut rows: BTreeMap<&str, Row> = BTreeMap::new();
    for (file, hits) in all {
        let Some(krate) = plan.crate_of(file) else {
            continue;
        };
        let row = rows.entry(&krate.name).or_insert_with(|| Row {
            name: krate.name.clone(),
            ..Row::default()
        });
        let entry_point = plan.is_entry_point(file);
        for (line, n) in hits {
            row.lines += 1;
            row.own_lines += usize::from(!entry_point);
            row.all += usize::from(*n > 0);
            for (i, layer) in TestLayer::ALL.iter().enumerate() {
                if entry_point && *layer != TestLayer::EndToEnd {
                    continue;
                }
                let ran = layers.iter().filter(|(l, _)| l == layer).any(|(_, lines)| {
                    lines
                        .get(file)
                        .and_then(|f| f.get(line))
                        .is_some_and(|h| *h > 0)
                });
                row.by_layer[i] += usize::from(ran);
            }
        }
    }

    rows.into_values().collect()
}

/// The row of the crate `name`: `None` when [`tally`] found no line of
/// it, not even one of an entry point.
#[must_use]
pub fn row_of(rows: Vec<Row>, name: &str) -> Option<Row> {
    rows.into_iter().find(|row| row.name == name)
}

/// `covered` of `lines` as a percentage; no lines counts as all of them.
#[must_use]
pub fn percent(covered: usize, lines: usize) -> f64 {
    if lines == 0 {
        100.0
    } else {
        ratio(covered) * 100.0 / ratio(lines)
    }
}

/// A line count as a float; counts this size convert exactly.
fn ratio(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The rows as a Markdown table, a row for the whole workspace last.
#[must_use]
pub fn table(rows: &[Row]) -> String {
    let mut out = String::from(
        "| Crate | Lines | Unit | Integration | End-to-end | All |\n| --- | ---: | ---: | ---: | ---: | ---: |\n",
    );
    let mut total = Row {
        name: "**workspace**".into(),
        ..Row::default()
    };
    for row in rows {
        total.lines += row.lines;
        total.own_lines += row.own_lines;
        total.all += row.all;
        for (sum, n) in total.by_layer.iter_mut().zip(row.by_layer) {
            *sum += n;
        }
    }
    for row in rows.iter().chain([&total]) {
        let [unit, integration, e2e] = TestLayer::ALL.map(|layer| {
            format!(
                "{:.1}%",
                percent(row.by_layer[layer as usize], row.measured(layer))
            )
        });
        let all = format!("{:.1}%", percent(row.all, row.lines));
        let _ = writeln!(
            out,
            "| {} | {} | {unit} | {integration} | {e2e} | {all} |",
            row.name, row.lines
        );
    }

    out
}

impl Row {
    /// The lines `layer` is measured against: a crate's own lines for
    /// the unit and integration test layers, every line for the
    /// end-to-end one, which alone proves the entry points.
    #[must_use]
    pub fn measured(&self, layer: TestLayer) -> usize {
        if layer == TestLayer::EndToEnd {
            self.lines
        } else {
            self.own_lines
        }
    }
}

/// One crate's lines run by its own unit tests, in the form
/// `scripts/ci-local.sh` parses:
/// `store: 99.6% of its lines (3451/3464) run by its unit tests`.
#[must_use]
pub fn unit_line(row: &Row) -> String {
    let covered = row.by_layer[TestLayer::Unit as usize];
    let lines = row.measured(TestLayer::Unit);
    format!(
        "{}: {:.1}% of its lines ({covered}/{lines}) run by its unit tests",
        row.name,
        percent(covered, lines)
    )
}

/// The lines of the crate `name` that its unit tests, measured in
/// `unit`, never ran. Each file with one has a line, sorted by path and
/// named from the workspace root, such as
/// `  crates/store/src/purge.rs: 12, 40-44`. Entry points are left out,
/// as [`tally`] leaves them out of unit coverage.
#[must_use]
pub fn missed_lines(plan: &Plan, name: &str, unit: &Lines) -> String {
    let mut out = String::new();
    let counted = unit.iter().filter(|(file, _)| {
        !plan.is_entry_point(file) && plan.crate_of(file).is_some_and(|c| c.name == name)
    });
    for (file, hits) in counted {
        let missed = line_ranges(hits);
        if !missed.is_empty() {
            let path = file.strip_prefix(&plan.root).unwrap_or(file);
            let _ = writeln!(out, "  {}: {missed}", path.display());
        }
    }

    out
}

/// The lines in `hits` that never ran, consecutive ones joined into a
/// line range: `12, 40-44`.
fn line_ranges(hits: &BTreeMap<u32, u64>) -> String {
    let mut joined: Vec<(u32, u32)> = Vec::new();
    for (line, _) in hits.iter().filter(|(_, n)| **n == 0) {
        match joined.last_mut() {
            Some((_, last)) if *last + 1 == *line => *last = *line,
            _ => joined.push((*line, *line)),
        }
    }
    let words = joined.into_iter().map(|(first, last)| {
        if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        }
    });

    words.collect::<Vec<_>>().join(", ")
}

/// Every floor of `plan` a row falls short of, one line each.
#[must_use]
pub fn shortfalls(plan: &Plan, rows: &[Row]) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows {
        out.extend(
            TestLayer::ALL
                .iter()
                .filter_map(|l| layer_shortfall(plan, row, *l, &format!("the {l} test layer"))),
        );
        out.extend(shortfall(
            &row.name,
            "every test layer together",
            plan.floors_of(&row.name).all,
            row.all,
            row.lines,
        ));
    }

    out
}

/// How one crate's own unit tests fall short of its unit floor, and why
/// CI's unit layer may still meet it: `None` when they meet it, or the
/// crate has none.
#[must_use]
pub fn unit_shortfall(plan: &Plan, row: &Row) -> Option<String> {
    layer_shortfall(plan, row, TestLayer::Unit, "its own unit tests")
        .map(|text| format!("{text}; CI also counts the lines another crate's unit tests run"))
}

/// How a row falls short of its floor for `layer`, whose tests the text
/// calls `what`: `None` when it meets it, or has none.
fn layer_shortfall(plan: &Plan, row: &Row, layer: TestLayer, what: &str) -> Option<String> {
    shortfall(
        &row.name,
        what,
        plan.floors_of(&row.name).of(layer),
        row.by_layer[layer as usize],
        row.measured(layer),
    )
}

/// How the crate `name`, with `covered` of its `lines` run in `what`,
/// falls short of `floor`: `None` when it meets it, or there is none.
fn shortfall(
    name: &str,
    what: &str,
    floor: Option<f64>,
    covered: usize,
    lines: usize,
) -> Option<String> {
    let floor = floor?;
    let got = percent(covered, lines);

    (got < floor).then(|| {
        format!(
            "coverage: {name} is at {got:.1}% of its lines ({covered}/{lines}) in {what}, want {floor}%"
        )
    })
}

#[cfg(test)]
mod tests;
