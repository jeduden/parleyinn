//! The comparison with the previous review's report.

use std::collections::BTreeMap;

use super::{count, label, table, usd};
use crate::usage_report::Report;

/// A signed dollar difference.
fn delta(now: f64, before: f64) -> String {
    format!("{:+.4}", now - before)
}

/// The review's totals, then each run's cost, side by side.
pub fn table_of(now: &Report, before: &Report) -> String {
    let tokens = |r: &Report| count(r.tokens.total());
    let rows = vec![
        vec![
            "total cost".to_owned(),
            usd(before.total_cost_usd),
            usd(now.total_cost_usd),
            delta(now.total_cost_usd, before.total_cost_usd),
        ],
        vec![
            "agents run".to_owned(),
            before.agents_run.to_string(),
            now.agents_run.to_string(),
            String::new(),
        ],
        vec![
            "runs".to_owned(),
            before.runs.len().to_string(),
            now.runs.len().to_string(),
            String::new(),
        ],
        vec![
            "tokens".to_owned(),
            tokens(before),
            tokens(now),
            String::new(),
        ],
        vec![
            "cache read cost".to_owned(),
            usd(before.class_cost.cache_read),
            usd(now.class_cost.cache_read),
            delta(now.class_cost.cache_read, before.class_cost.cache_read),
        ],
        vec![
            "output cost".to_owned(),
            usd(before.class_cost.output),
            usd(now.class_cost.output),
            delta(now.class_cost.output, before.class_cost.output),
        ],
    ];
    let mut out = table(&["", "previous", "this", "change"], 1, &rows);
    out.push_str(&per_run(now, before));

    out
}

/// Each run in either review, this review's dearest first.
fn per_run(now: &Report, before: &Report) -> String {
    let key = |r: &crate::usage_report::RunUse| label(r);
    let was: BTreeMap<String, f64> = before.runs.iter().map(|r| (key(r), r.cost_usd)).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    for run in &now.runs {
        let name = key(run);
        let prior = was.get(&name).copied();
        seen.insert(name.clone());
        rows.push(vec![
            name,
            prior.map_or_else(|| "not run".to_owned(), usd),
            usd(run.cost_usd),
            delta(run.cost_usd, prior.unwrap_or(0.0)),
        ]);
    }
    for (name, cost) in &was {
        if !seen.contains(name) {
            rows.push(vec![
                name.clone(),
                usd(*cost),
                "not run".to_owned(),
                delta(0.0, *cost),
            ]);
        }
    }

    table(&["agent run", "previous", "this", "change"], 1, &rows)
}
