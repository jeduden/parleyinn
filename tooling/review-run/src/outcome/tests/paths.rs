//! An answer's path against the reported one: a tail of it, at a `/`.

use super::*;

fn report_at(place: &str) -> String {
    format!("{place} — if not addressed: a long line hides a bug — I9")
}

fn kept_at(place: &str) -> String {
    format!("{place} — blocking — a long line hides a bug — I9")
}

/// The places of `reported` that an answer of one kept finding at each
/// of `answered` weighs nowhere.
fn missed_places(reported: &[&str], answered: &[&str]) -> Vec<String> {
    let reports: Vec<String> = reported.iter().map(|p| report_at(p)).collect();
    let answer: Vec<String> = answered.iter().map(|p| kept_at(p)).collect();

    missed(reports.iter().map(String::as_str), &answer.join("\n"))
}

#[test]
fn an_answer_that_shortens_the_reported_path_still_weighs_it() {
    let report = report_at("crates/parinn/src/index_gaps.rs:84");

    assert!(missed([report.as_str()], &kept_at("index_gaps.rs:84")).is_empty());
    assert!(missed([report.as_str()], &kept_at("src/index_gaps.rs:84")).is_empty());
    assert!(missed([report.as_str()], "dropped — index_gaps.rs:84 — noise").is_empty());
    assert_eq!(
        missed([report.as_str()], &kept_at("index_gaps.rs:85")),
        ["crates/parinn/src/index_gaps.rs:84"]
    );
}

#[test]
fn an_answer_that_lengthens_the_reported_path_still_weighs_it() {
    let report = report_at("trust-and-flow.md:24");
    let answer = kept_at("docs/domain-model/trust-and-flow.md:24");

    assert!(missed([report.as_str()], &answer).is_empty());
    assert_eq!(
        missed(
            [report.as_str()],
            &kept_at("docs/domain-model/trust-and-flow.md:25")
        ),
        ["trust-and-flow.md:24"]
    );
}

#[test]
fn an_ambiguous_basename_weighs_nothing() {
    let reports = [
        report_at("crates/a/src/lib.rs:5"),
        report_at("crates/b/src/lib.rs:5"),
    ];
    let both: Vec<&str> = reports.iter().map(String::as_str).collect();

    assert_eq!(
        missed(both.clone(), &kept_at("lib.rs:5")),
        ["crates/a/src/lib.rs:5", "crates/b/src/lib.rs:5"]
    );
    assert_eq!(
        missed(both, &kept_at("crates/a/src/lib.rs:5")),
        ["crates/b/src/lib.rs:5"]
    );
}

#[test]
fn a_longer_path_weighs_the_reported_one_where_no_report_names_it() {
    // The first three are weighings reviews took as partial: a bare name
    // that two other reported paths end in, a path with directories, and
    // one the generalist spelled by way of another directory.
    for (reported, answered) in [
        (
            vec![
                "rulings.rs:304",
                "src/cli/rulings.rs:47",
                "src/rulings.rs:9",
            ],
            vec![
                "src/rulings.rs:304",
                "src/cli/rulings.rs:47",
                "src/rulings.rs:9",
            ],
        ),
        (
            vec!["tests/bdd/hooks.rs:457"],
            vec!["tooling/tests/bdd/hooks.rs:457"],
        ),
        (
            vec!["crates/a/src/held.rs:220"],
            vec!["docs/../crates/a/src/held.rs:220"],
        ),
        (vec!["src/a.rs:3"], vec!["lib/src/a.rs:1-9"]),
        (vec!["src/a.rs:3"], vec!["pr-head/lib/src/a.rs:3"]),
    ] {
        assert!(
            missed_places(&reported, &answered).is_empty(),
            "{reported:?}"
        );
    }
    // The answer weighs that one place: no other path and no other line.
    assert_eq!(
        missed_places(&["lib.rs:5", "crates/b/lib.rs:5"], &["x/lib.rs:5"]),
        ["crates/b/lib.rs:5"]
    );
    assert_eq!(
        missed_places(&["src/a.rs:3"], &["lib/src/a.rs:4"]),
        ["src/a.rs:3"]
    );
}

#[test]
fn a_longer_path_weighs_only_its_own_finding_where_a_report_names_it() {
    let reported = ["lib.rs:5", "crates/a/lib.rs:3", "crates/b/lib.rs:7"];

    // The range covers the place reported in its own file, so it weighs
    // that finding, whichever file the bare name means.
    for answered in ["crates/a/lib.rs:1-9", "pr-head/crates/a/lib.rs:1-9"] {
        assert_eq!(
            missed_places(&reported, &[answered]),
            ["crates/b/lib.rs:7", "lib.rs:5"],
            "{answered}"
        );
    }
    assert_eq!(
        missed_places(
            &["src/a.rs:3", "pr-head/lib/src/a.rs:3"],
            &["lib/src/a.rs:3"]
        ),
        ["src/a.rs:3"]
    );
}

#[test]
fn a_lengthened_path_is_found_after_any_text_before_it() {
    let report = report_at("trust-and-flow.md:24");

    for answer in [
        "dropped — docs/model/trust-and-flow.md:24 — noise",
        "dropped —docs/model/trust-and-flow.md:24 — noise",
    ] {
        assert!(missed([report.as_str()], answer).is_empty(), "{answer}");
    }
}

#[test]
fn a_short_and_a_long_spelling_of_one_path_reported_together_are_one_place() {
    let reports = [
        report_at("trust-and-flow.md:24"),
        report_at("docs/domain-model/trust-and-flow.md:24"),
    ];
    let both: Vec<&str> = reports.iter().map(String::as_str).collect();

    for answered in [
        "docs/domain-model/trust-and-flow.md:24",
        "pr-head/docs/domain-model/trust-and-flow.md:24",
        "trust-and-flow.md:24",
    ] {
        assert!(
            missed(both.clone(), &kept_at(answered)).is_empty(),
            "{answered}"
        );
    }
}

#[test]
fn a_bare_name_with_two_longer_spellings_reported_at_its_line_stays_ambiguous() {
    let reports = [
        report_at("lib.rs:5"),
        report_at("crates/a/lib.rs:5"),
        report_at("crates/b/lib.rs:5"),
    ];
    let all: Vec<&str> = reports.iter().map(String::as_str).collect();

    assert_eq!(
        missed(all, &kept_at("crates/a/lib.rs:5")),
        ["crates/b/lib.rs:5", "lib.rs:5"]
    );
}

#[test]
fn a_path_with_directories_is_not_a_longer_one_reported_at_its_line() {
    let reports = [report_at("src/a.rs:3"), report_at("lib/src/a.rs:3")];
    let both: Vec<&str> = reports.iter().map(String::as_str).collect();

    assert_eq!(missed(both, &kept_at("lib/src/a.rs:3")), ["src/a.rs:3"]);
}
