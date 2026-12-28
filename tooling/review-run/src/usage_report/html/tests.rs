use super::*;
use crate::usage_report::{BundleUse, Duplication, FileUse, Handed, ModelUse, Repeated, TierUse};

fn run(agent: &str, tier: &str, cost: f64) -> RunUse {
    let m = ModelUse {
        model: "claude-haiku-5-5".to_owned(),
        calls: 2,
        input_tokens: 10,
        output_tokens: 20,
        cache_read_input_tokens: 300,
        cache_creation_input_tokens: 40,
        cache_creation_ephemeral_5m_input_tokens: 10,
        cache_creation_ephemeral_1h_input_tokens: 30,
        cost_usd: cost,
        ..ModelUse::default()
    };
    RunUse {
        agent: agent.to_owned(),
        tier: tier.to_owned(),
        attempt: "final".to_owned(),
        model: "claude-haiku-5-5".to_owned(),
        outcome: "success".to_owned(),
        turns: 3,
        duration_ms: 1500,
        cost_usd: cost,
        handed: Handed {
            context_bytes: 1200,
            diff_bytes: 800,
            bundle_bytes: 0,
            reports_bytes: 5,
        },
        files: (0..15)
            .map(|n| FileUse {
                path: format!("<f{n}>.rs"),
                tool: "read".to_owned(),
                count: 15 - n,
                bytes: 2000,
            })
            .collect(),
        models: vec![ModelUse {
            class_cost: m.share_cost(),
            ..m
        }],
        ..RunUse::default()
    }
}

fn report(cost: f64) -> Report {
    let runs = vec![
        run("lang-rust", "specialist", cost),
        run("review-code", "generalist", cost * 2.0),
    ];
    let tier = |name: &str, r: &RunUse| TierUse {
        tier: name.to_owned(),
        runs: 1,
        cost_usd: r.cost_usd,
        tokens: r.tokens(),
        class_cost: r.models[0].class_cost,
    };
    let tiers = vec![tier("specialist", &runs[0]), tier("generalist", &runs[1])];
    Report {
        cap_usd: 5.0,
        spent_before_usd: 1.0,
        total_cost_usd: cost * 3.0,
        agents_run: 2,
        wall_ms: Some(90_000),
        agent_ms: 3000,
        tokens: tiers[0].tokens.plus(&tiers[1].tokens),
        class_cost: tiers[0].class_cost.plus(&tiers[1].class_cost),
        models: runs[0].models.clone(),
        tiers,
        runs,
        duplication: Duplication {
            context_files: 2,
            context_bytes: 2400,
            ids_quoted: 3,
            ids_repeated: 1,
            repeats: 1,
            repeat_bytes: 500,
            top: vec![Repeated {
                id: "PIN-02".to_owned(),
                files: 2,
                bytes: 500,
            }],
            bundle_bytes: 9000,
            bundle_to: vec![BundleUse {
                agent: "review-code".to_owned(),
                bytes: 9000,
                read: true,
            }],
        },
        notes: vec!["read <x>: gone".to_owned()],
    }
}

#[test]
fn text_and_numbers_are_formatted_and_escaped() {
    assert_eq!(
        esc("<a href=\"x\">&'"),
        "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
    );
    assert_eq!(usd(1.23456), "$1.2346");
    assert_eq!(count(0), "0");
    assert_eq!(count(999), "999");
    assert_eq!(count(1000), "1 000");
    assert_eq!(count(1234567), "1 234 567");
    assert_eq!(bytes(999), "999 B");
    assert_eq!(bytes(12_345), "12 345 B (12.3 KB)");
    assert_eq!(secs(1550), "1.6 s");
}

#[test]
fn a_table_escapes_every_cell_and_right_aligns_its_numbers() {
    let t = table(&["a", "b"], 1, &[vec!["<x>".to_owned(), "1".to_owned()]]);

    assert!(t.contains("<th>a</th><th class=\"n\">b</th>"));
    assert!(t.contains("<td>&lt;x&gt;</td><td class=\"n\">1</td>"));
}

#[test]
fn a_table_without_a_head_has_no_header_row() {
    let t = table(&[], 0, &[vec!["k".to_owned(), "v".to_owned()]]);

    assert!(!t.contains("<th"));
    assert!(t.contains("<td class=\"n\">v</td>"));
}

#[test]
fn the_page_holds_every_section_and_no_script_or_link() {
    let page = render(&report(0.5), None);

    for section in [
        "Review token usage",
        "total cost",
        "$1.5000",
        "cost cap used",
        "$2.5000 of 5 USD, 50%",
        "Cost by token class",
        "By model",
        "By agent run, the dearest first",
        "What each agent was handed",
        "Files each agent read and searched",
        "and 3 more in usage.json",
        "Duplication within the review",
        "Most repeated ids",
        "The bundle written to each generalist",
        "Not read",
        "read &lt;x&gt;: gone",
        "&lt;f0&gt;.rs",
    ] {
        assert!(page.contains(section), "{section}");
    }
    assert!(!page.contains("Against the previous review"));
    for banned in [
        "<script",
        "http://www.w3.org/2000/svg\" xmlns",
        "<link",
        "src=",
        "href=",
        "@import",
        "url(",
    ] {
        assert!(!page.contains(banned), "{banned}");
    }
    assert_eq!(page.matches("<rect").count(), 15);
}

#[test]
fn a_page_without_a_wall_time_files_or_notes_says_so() {
    let mut r = report(0.5);
    r.wall_ms = None;
    r.notes.clear();
    r.runs.iter_mut().for_each(|run| run.files.clear());
    r.spent_before_usd = 0.0;
    r.cap_usd = 0.0;

    let page = render(&r, None);

    assert!(page.contains("not known"));
    assert!(page.contains("No agent read or searched a path."));
    assert!(!page.contains("Not read"));
    assert!(page.contains("0%"));
}

#[test]
fn bars_scale_to_the_round_and_an_empty_round_draws_none_wide() {
    let mut r = report(0.5);
    let page = render(&r, None);
    // The whole review's bar spans the full width: its segments add to it.
    let widths: Vec<f64> = page
        .split("<rect")
        .skip(1)
        .take(5)
        .map(|s| {
            s.split("width=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    assert!(
        (widths.iter().sum::<f64>() - 490.0).abs() < 0.3,
        "{widths:?}"
    );

    r.class_cost = Classes::default();
    r.tiers.clear();
    let page = render(&r, None);
    assert!(page.contains("width=\"0.0\""));
}

#[test]
fn a_run_is_labelled_by_its_agent_part_and_attempt() {
    let mut r = run("srs-pin", "specialist", 0.1);
    assert_eq!(label(&r), "srs-pin");
    r.part = Some(2);
    r.attempt = "first".to_owned();
    assert_eq!(label(&r), "srs-pin part 2 (first attempt)");
    r.part = None;
    r.attempt = "asked".to_owned();
    assert_eq!(label(&r), "srs-pin (asked once more)");
    r.attempt = "skipped".to_owned();
    assert_eq!(label(&r), "srs-pin (asked for skipped places)");
}

#[test]
fn the_comparison_sets_each_run_against_the_previous_review_s() {
    let now = report(0.5);
    let mut before = report(0.25);
    before.runs.remove(1);
    before.runs.push(run("gone", "specialist", 0.1));

    let page = render(&now, Some(&before));

    assert!(page.contains("Against the previous review"));
    assert!(page.contains("+0.7500"));
    assert!(page.contains("<td>review-code</td><td class=\"n\">not run</td>"));
    assert!(page.contains("<td>gone</td><td class=\"n\">$0.1000</td><td class=\"n\">not run</td><td class=\"n\">-0.1000</td>"));
    assert!(page.contains("<td>lang-rust</td><td class=\"n\">$0.2500</td><td class=\"n\">$0.5000</td><td class=\"n\">+0.2500</td>"));
}
