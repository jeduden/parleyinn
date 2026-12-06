//! The page's tables.

use super::{bytes, count, esc, label, secs, table, usd};
use crate::usage_report::Report;

/// A tier's or the round's tokens and cost, class by class.
pub fn classes(r: &Report) -> String {
    let mut head = vec![
        "class".to_owned(),
        "tokens".to_owned(),
        "cost".to_owned(),
        "share".to_owned(),
    ];
    for t in &r.tiers {
        head.push(format!("{} cost", t.tier));
    }
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    let total = r.class_cost.total();
    let rows: Vec<Vec<String>> = (0..5)
        .map(|at| {
            let (name, cost) = r.class_cost.list()[at];
            let share = if total > 0.0 {
                100.0 * cost / total
            } else {
                0.0
            };
            let mut row = vec![
                name.to_owned(),
                count(r.tokens.list()[at].1),
                usd(cost),
                format!("{share:.1}%"),
            ];
            row.extend(r.tiers.iter().map(|t| usd(t.class_cost.list()[at].1)));
            row
        })
        .collect();
    format!(
        "{}<p class=\"note\">Each class's cost is the model's reported cost shared out by tokens \
         times the API's price ratios (output 5, cache write 1.25 for five minutes and 2 for an \
         hour, cache read 0.1, fresh input 1), so the classes add to the cost the results report.</p>\n",
        table(&head, 1, &rows)
    )
}

/// One row per model.
pub fn models(r: &Report) -> String {
    let rows: Vec<Vec<String>> = r
        .models
        .iter()
        .map(|m| {
            vec![
                m.model.clone(),
                count(m.calls),
                count(m.input_tokens),
                count(m.output_tokens),
                count(m.cache_read_input_tokens),
                count(m.cache_creation_input_tokens),
                count(m.cache_creation_ephemeral_5m_input_tokens),
                count(m.cache_creation_ephemeral_1h_input_tokens),
                usd(m.cost_usd),
            ]
        })
        .collect();

    table(
        &[
            "model",
            "calls",
            "input",
            "output",
            "cache read",
            "cache write",
            "write 5m",
            "write 1h",
            "cost",
        ],
        1,
        &rows,
    )
}

/// One row per run, the dearest first, with every field.
pub fn agents(r: &Report) -> String {
    let rows: Vec<Vec<String>> = r
        .runs
        .iter()
        .map(|run| {
            let t = run.tokens();
            vec![
                label(run),
                run.tier.clone(),
                run.model.clone(),
                run.outcome.clone(),
                run.turns.to_string(),
                secs(run.duration_ms),
                count(t.fresh_input),
                count(t.output),
                count(t.cache_read),
                count(t.cache_write_5m),
                count(t.cache_write_1h),
                usd(run.cost_usd),
            ]
        })
        .collect();

    table(
        &[
            "agent",
            "tier",
            "model",
            "outcome",
            "turns",
            "time",
            "input",
            "output",
            "cache read",
            "write 5m",
            "write 1h",
            "cost",
        ],
        4,
        &rows,
    )
}

/// What each run was handed, in bytes.
pub fn handed(r: &Report) -> String {
    let rows: Vec<Vec<String>> = r
        .runs
        .iter()
        .map(|run| {
            let h = &run.handed;
            vec![
                label(run),
                bytes(h.context_bytes),
                bytes(h.diff_bytes),
                bytes(h.bundle_bytes),
                bytes(h.reports_bytes),
                bytes(h.total()),
            ]
        })
        .collect();

    table(
        &[
            "agent",
            "context",
            "diff",
            "bundle",
            "reports read",
            "total",
        ],
        1,
        &rows,
    )
}

/// The files each run read or searched, `limit` of them.
pub fn files(r: &Report, limit: usize) -> String {
    let mut out = String::new();
    for run in r.runs.iter().filter(|run| !run.files.is_empty()) {
        let rows: Vec<Vec<String>> = run
            .files
            .iter()
            .take(limit)
            .map(|f| {
                vec![
                    f.path.clone(),
                    f.tool.clone(),
                    f.count.to_string(),
                    bytes(f.bytes),
                ]
            })
            .collect();
        let more = run.files.len().saturating_sub(limit);
        out.push_str(&format!(
            "<h3>{}</h3>\n{}",
            esc(&label(run)),
            table(&["file", "tool", "calls", "size"], 2, &rows)
        ));
        if more > 0 {
            out.push_str(&format!(
                "<p class=\"note\">and {more} more in usage.json</p>\n"
            ));
        }
    }
    if out.is_empty() {
        out.push_str("<p>No agent read or searched a path.</p>\n");
    }

    out
}

/// The repeated ids and the bundle each generalist was handed.
pub fn duplication(r: &Report) -> String {
    let d = &r.duplication;
    let summary = vec![
        vec![
            "context files".to_owned(),
            format!("{} ({})", d.context_files, bytes(d.context_bytes)),
        ],
        vec![
            "requirement ids quoted".to_owned(),
            d.ids_quoted.to_string(),
        ],
        vec![
            "ids quoted in more than one file".to_owned(),
            d.ids_repeated.to_string(),
        ],
        vec![
            "quotes past the first file".to_owned(),
            d.repeats.to_string(),
        ],
        vec!["bytes of those quotes".to_owned(), bytes(d.repeat_bytes)],
    ];
    let top: Vec<Vec<String>> = d
        .top
        .iter()
        .map(|t| vec![t.id.clone(), t.files.to_string(), bytes(t.bytes)])
        .collect();
    let bundle: Vec<Vec<String>> = d
        .bundle_to
        .iter()
        .map(|b| {
            vec![
                b.agent.clone(),
                bytes(b.bytes),
                if b.read { "read" } else { "not read" }.to_owned(),
            ]
        })
        .collect();
    let mut out = table(&["", ""], 9, &summary);
    out.push_str("<h3>Most repeated ids</h3>\n");
    out.push_str(&table(&["id", "files", "bytes past the first"], 1, &top));
    out.push_str(&format!(
        "<h3>The bundle written to each generalist ({})</h3>\n",
        bytes(d.bundle_bytes)
    ));
    out.push_str(&table(&["generalist", "bundle", "log shows"], 1, &bundle));

    out
}

/// What could not be read, each a counted failure.
pub fn notes(r: &Report) -> String {
    if r.notes.is_empty() {
        return String::new();
    }
    let items: String = r
        .notes
        .iter()
        .map(|n| format!("<li>{}</li>\n", esc(n)))
        .collect();

    format!("<h2>Not read</h2>\n<ul>\n{items}</ul>\n")
}
