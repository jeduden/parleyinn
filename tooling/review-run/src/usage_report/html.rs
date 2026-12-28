//! The report's page: one self-contained HTML file, its style inline,
//! its charts inline SVG, no script, no link and no font from anywhere.
//! Colour marks the token classes and nothing else; every number is in
//! a table too. Text that came from a log, an agent's path among it, is
//! escaped.

use std::fmt::Write;

use super::{Classes, Report, RunUse, to_f64};

mod compare;
mod tables;

/// The token classes' colours, in [`Classes::list`] order.
const COLOURS: [&str; 5] = ["#4e79a7", "#f28e2b", "#e15759", "#76b7b2", "#59a14f"];
/// How many files an agent's list shows.
const FILES_SHOWN: usize = 12;
/// The bar chart's width and a bar's height, in pixels.
const WIDTH: f64 = 640.0;
const BAR: f64 = 26.0;

const STYLE: &str = "body{font:15px/1.45 system-ui,sans-serif;max-width:1100px;margin:2em auto;\
padding:0 1em;color:#222}h1{font-size:1.5em}h2{font-size:1.2em;margin-top:2em;\
border-bottom:1px solid #ccc}table{border-collapse:collapse;margin:.6em 0}\
th,td{border:1px solid #ccc;padding:.2em .6em;text-align:left;vertical-align:top}\
th{background:#f4f4f4}td.n,th.n{text-align:right;font-variant-numeric:tabular-nums}\
.k{display:inline-block;width:.9em;height:.9em;margin:0 .3em 0 1em;vertical-align:-.1em}\
.note{color:#555}code{font-size:.9em}";

/// `text` safe in HTML text and in an attribute's value.
#[must_use]
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }

    out
}

/// US dollars, to four places.
#[must_use]
pub fn usd(v: f64) -> String {
    format!("${v:.4}")
}

/// A count with a space between its thousands.
#[must_use]
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }

    out
}

/// Bytes, as a count of bytes with kilobytes beside it from 1 000 up.
#[must_use]
pub fn bytes(n: u64) -> String {
    if n < 1000 {
        return format!("{n} B");
    }

    format!("{} B ({:.1} KB)", count(n), to_f64(n) / 1000.0)
}

/// Seconds, to one place, of `ms`.
#[must_use]
pub fn secs(ms: u64) -> String {
    format!("{:.1} s", to_f64(ms) / 1000.0)
}

/// A table: `head`'s columns from `numeric` on are right-aligned; every
/// cell is escaped. With no `head` it has no header row.
#[must_use]
pub fn table(head: &[&str], numeric: usize, rows: &[Vec<String>]) -> String {
    let cell = |tag: &str, at: usize, text: &str| {
        let class = if at >= numeric { " class=\"n\"" } else { "" };
        format!("<{tag}{class}>{}</{tag}>", esc(text))
    };
    let mut out = String::from("<table>\n");
    if !head.is_empty() {
        out.push_str("<tr>");
        for (at, h) in head.iter().enumerate() {
            out.push_str(&cell("th", at, h));
        }
        out.push_str("</tr>\n");
    }
    for row in rows {
        out.push_str("<tr>");
        for (at, text) in row.iter().enumerate() {
            out.push_str(&cell("td", at, text));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>\n");

    out
}

/// The legend of the five classes.
fn legend() -> String {
    let mut out = String::from("<p>");
    for (at, (name, _)) in Classes::<f64>::default().list().iter().enumerate() {
        let _ = write!(
            out,
            "<span class=\"k\" style=\"background:{}\"></span>{name}",
            COLOURS[at]
        );
    }
    out.push_str("</p>\n");

    out
}

/// One stacked bar of `classes`, drawn to `scale` dollars across the
/// whole width, labelled `label` with its total.
fn bar(label: &str, classes: &Classes<f64>, scale: f64, y: f64) -> String {
    let mut out = format!(
        "<text x=\"0\" y=\"{:.0}\" font-size=\"13\">{}</text>\n",
        y + BAR * 0.7,
        esc(label)
    );
    let mut x = 150.0;
    let room = WIDTH - 150.0;
    for (at, (name, v)) in classes.list().iter().enumerate() {
        let w = if scale > 0.0 { room * v / scale } else { 0.0 };
        let _ = writeln!(
            out,
            "<rect x=\"{x:.1}\" y=\"{y:.0}\" width=\"{w:.1}\" height=\"{BAR}\" fill=\"{}\"><title>{} {}</title></rect>",
            COLOURS[at],
            esc(name),
            usd(*v)
        );
        x += w;
    }
    let _ = writeln!(
        out,
        "<text x=\"{:.1}\" y=\"{:.0}\" font-size=\"13\">{}</text>",
        x + 6.0,
        y + BAR * 0.7,
        usd(classes.total())
    );

    out
}

/// The stacked bars: the whole review, then each tier, on one scale.
fn bars(r: &Report) -> String {
    let mut rows: Vec<(String, Classes<f64>)> = vec![("all".to_owned(), r.class_cost)];
    rows.extend(r.tiers.iter().map(|t| (t.tier.clone(), t.class_cost)));
    let height = (BAR + 8.0) * to_f64(u64::try_from(rows.len()).unwrap_or(0)) + 4.0;
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{height:.0}\" \
         role=\"img\" aria-label=\"cost by token class\">\n",
        WIDTH + 80.0
    );
    for (at, (label, classes)) in rows.iter().enumerate() {
        out.push_str(&bar(
            label,
            classes,
            r.class_cost.total(),
            (BAR + 8.0) * to_f64(u64::try_from(at).unwrap_or(0)),
        ));
    }
    out.push_str("</svg>\n");

    out
}

/// The headline.
fn headline(r: &Report) -> String {
    let used = r.spent_before_usd + r.total_cost_usd;
    let wall = r.wall_ms.map_or_else(|| "not known".to_owned(), secs);
    let rows = vec![
        vec!["total cost".to_owned(), usd(r.total_cost_usd)],
        vec![
            "cost cap used".to_owned(),
            format!(
                "{} of {} USD, {:.0}%, with {} spent by earlier reviews of the pull request",
                usd(used),
                r.cap_usd,
                if r.cap_usd > 0.0 {
                    100.0 * used / r.cap_usd
                } else {
                    0.0
                },
                usd(r.spent_before_usd)
            ),
        ],
        vec![
            "agents run".to_owned(),
            format!(
                "{} ({} runs, attempts and parts counted)",
                r.agents_run,
                r.runs.len()
            ),
        ],
        vec!["wall time".to_owned(), wall],
        vec!["agent time added up".to_owned(), secs(r.agent_ms)],
    ];

    table(&[], 9, &rows)
}

/// The page for `report`, compared with `previous` when given.
#[must_use]
pub fn render(report: &Report, previous: Option<&Report>) -> String {
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>Review token usage</title><style>{STYLE}</style></head><body>\n\
         <h1>Review token usage</h1>\n{}",
        headline(report)
    );
    out.push_str("<h2>Cost by token class</h2>\n");
    out.push_str(&legend());
    out.push_str(&bars(report));
    out.push_str(&tables::classes(report));
    out.push_str("<h2>By model</h2>\n");
    out.push_str(&tables::models(report));
    out.push_str("<h2>By agent run, the dearest first</h2>\n");
    out.push_str(&tables::agents(report));
    out.push_str("<h2>What each agent was handed</h2>\n");
    out.push_str(&tables::handed(report));
    out.push_str("<h2>Files each agent read and searched</h2>\n");
    out.push_str(&tables::files(report, FILES_SHOWN));
    out.push_str("<h2>Duplication within the review</h2>\n");
    out.push_str(&tables::duplication(report));
    if let Some(previous) = previous {
        out.push_str("<h2>Against the previous review</h2>\n");
        out.push_str(&compare::table_of(report, previous));
    }
    out.push_str(&tables::notes(report));
    out.push_str("</body></html>\n");

    out
}

/// The row label of a run: its agent, part and attempt.
#[must_use]
pub fn label(run: &RunUse) -> String {
    let part = run.part.map_or_else(String::new, |p| format!(" part {p}"));
    let attempt = match run.attempt.as_str() {
        "final" => String::new(),
        crate::restate::ASKED => " (asked once more)".to_owned(),
        crate::skipped::SKIPPED => " (asked for skipped places)".to_owned(),
        attempt => format!(" ({attempt} attempt)"),
    };

    format!("{}{part}{attempt}", run.agent)
}

#[cfg(test)]
mod tests;
