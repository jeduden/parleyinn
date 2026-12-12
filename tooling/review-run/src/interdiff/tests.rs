use super::*;
use crate::findings::identity::Fid;

fn diff(body: &str, place: &str, base: &str) -> String {
    format!(
        "diff --git a/f.rs b/f.rs\nindex {base}..222 100644\n--- a/f.rs\n+++ b/f.rs\n@@ {place} @@\n ctx\n-old\n+{body}\n"
    )
}

fn tracked(path: &str, severity: &str) -> Tracked {
    Tracked {
        fid: Fid::new(path, vec![], "x"),
        line: 1,
        severity: severity.to_owned(),
        agent: "review-code".to_owned(),
        body: "x".to_owned(),
        first_seen_run: "h".to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

fn round(files: &[(&str, &str)]) -> Round {
    Round {
        head: "abc".to_owned(),
        files: files
            .iter()
            .map(|(p, f)| ((*p).to_owned(), (*f).to_owned()))
            .collect(),
    }
}

fn map(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    round(files).files
}

#[test]
fn a_merge_of_main_leaves_a_file_s_digest_unchanged() {
    let before = digests(&diff("new", "-1,2 +1,2", "111"));
    let after = digests(&diff("new", "-40,2 +44,2", "999"));
    let edited = digests(&diff("newer", "-1,2 +1,2", "111"));

    assert_eq!(before, after);
    assert_ne!(before, edited);
}

#[test]
fn a_round_reads_back_as_it_was_kept() {
    let r = Round::of("abc", &diff("new", "-1,2 +1,2", "111"));
    let text = serde_json::to_string(&r).unwrap();

    assert_eq!(Round::parse(&text).unwrap(), r);
    assert!(
        Round::parse("{\"head\":1}")
            .unwrap_err()
            .starts_with("malformed round")
    );
    assert!(Round::parse("{\"head\":\"a\",\"files\":{},\"x\":1}").is_err());
}

#[test]
fn no_previous_round_is_a_full_round() {
    let mode = decide(None, &[tracked("a", BLOCKING)], true, &map(&[("a", "1")]));

    assert_eq!(mode, Mode::Full(Why::NoPrevious));
    assert!(mode.summary().starts_with("full round: no previous"));
}

#[test]
fn a_head_that_is_not_an_ancestor_is_a_full_round() {
    let r = round(&[("a", "1")]);
    let mode = decide(
        Some(&r),
        &[tracked("a", BLOCKING)],
        false,
        &map(&[("a", "1")]),
    );

    assert_eq!(mode, Mode::Full(Why::NotAncestor));
}

#[test]
fn a_previous_round_that_kept_no_digests_is_a_full_round() {
    let r = round(&[]);
    let mode = decide(
        Some(&r),
        &[tracked("a", BLOCKING)],
        true,
        &map(&[("a", "1")]),
    );

    assert_eq!(mode, Mode::Full(Why::NoDigests));
    assert!(mode.summary().contains("kept no digests"));
}

#[test]
fn no_open_blocking_finding_is_a_full_round() {
    let r = round(&[("a", "1")]);
    for open in [vec![], vec![tracked("a", "nit")]] {
        let mode = decide(Some(&r), &open, true, &map(&[("a", "2")]));

        assert_eq!(mode, Mode::Full(Why::NoOpenBlocking));
    }
    assert!(Why::NoOpenBlocking.text().contains("blocking"));
    assert!(Why::NotAncestor.text().contains("ancestor"));
}

#[test]
fn an_open_blocking_finding_makes_an_interdiff_round_of_the_changed_files() {
    let r = round(&[("same", "1"), ("edited", "2"), ("dropped", "3")]);
    let now = map(&[("same", "1"), ("edited", "9"), ("added", "4")]);
    let found = [tracked("same", BLOCKING), tracked("edited", "nit")];
    let Mode::Interdiff(i) = decide(Some(&r), &found, true, &now) else {
        panic!("a full round");
    };

    assert_eq!(i.carried, ["same".to_owned()].into());
    assert_eq!(
        i.dispatch,
        ["added", "dropped", "edited"].map(String::from).into()
    );
    assert_eq!(carried_findings(&found, &i), vec![&found[0]]);
    assert_eq!(rechecked_findings(&found, &i), vec![&found[1]]);
}

#[test]
fn an_interdiff_round_says_each_file_it_did_not_dispatch() {
    let r = round(&[("a", "1"), ("b", "2")]);
    let found = [tracked("a", BLOCKING)];
    let none = decide(Some(&r), &found, true, &map(&[("a", "7"), ("b", "8")]));
    let some = decide(Some(&r), &found, true, &map(&[("a", "1"), ("b", "8")]));

    assert_eq!(
        none.summary(),
        "interdiff round: 2 file(s) dispatched, 0 not dispatched: none"
    );
    assert_eq!(
        some.summary(),
        "interdiff round: 1 file(s) dispatched, 1 not dispatched: \"a\""
    );
}

#[test]
fn only_an_interdiff_round_with_no_open_blocking_finding_is_followed_by_a_full_one() {
    let inter = Mode::Interdiff(Interdiff {
        dispatch: BTreeSet::new(),
        carried: BTreeSet::new(),
    });
    let full = Mode::Full(Why::NoPrevious);

    assert!(follows_full(&inter, 0));
    assert!(!follows_full(&inter, 1));
    assert!(!follows_full(&full, 0));
}

#[test]
fn the_gate_may_approve_from_a_full_round_alone() {
    let inter = Mode::Interdiff(Interdiff {
        dispatch: BTreeSet::new(),
        carried: BTreeSet::new(),
    });

    assert!(may_approve(&Mode::Full(Why::NotAncestor)));
    assert!(!may_approve(&inter));
}

fn changed(dispatch: &[&str]) -> Interdiff {
    Interdiff {
        dispatch: dispatch.iter().map(|p| (*p).to_owned()).collect(),
        carried: BTreeSet::new(),
    }
}

fn plan_of(dispatch: &str) -> Plan {
    Plan {
        class: "standard".to_owned(),
        touched: 0,
        dispatch: crate::plan::parse_dispatch(dispatch).unwrap(),
    }
}

fn section(path: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+b\n")
}

#[test]
fn a_carried_finding_is_listed_as_it_stood_marked_carried() {
    let found = [tracked("a", BLOCKING), tracked("b", "nit")];

    let got = carried_as_findings(&found, &changed(&["b"]).with_carried(&["a"]));

    assert_eq!(got.len(), 1);
    assert_eq!(
        (got[0].path.as_str(), got[0].severity.as_str()),
        ("a", BLOCKING)
    );
    assert_eq!(got[0].body, "carried: x");
    assert_eq!(got[0].line, 1);
}

impl Interdiff {
    fn with_carried(mut self, paths: &[&str]) -> Self {
        self.carried = paths.iter().map(|p| (*p).to_owned()).collect();
        self
    }
}

#[test]
fn the_recheck_note_lists_each_open_finding_and_is_empty_with_none() {
    let t = tracked("a.rs", BLOCKING);

    let note = recheck_note(&[&t]);

    assert!(note.contains("previous review to check again"));
    assert!(note.contains("- `a.rs:1` (blocking): x"));
    assert_eq!(recheck_note(&[]), "");
}

#[test]
fn narrowing_keeps_only_the_specialists_whose_diff_holds_a_dispatched_file() {
    let plan =
        plan_of(r#"{"review-code":["lang-rust","lang-toml"],"review-spec":["lang-markdown"]}"#);
    let diffs: BTreeMap<String, String> = [
        (
            "lang-rust",
            format!("{}{}", section("a.rs"), section("b.rs")),
        ),
        ("lang-toml", section("Cargo.toml")),
        ("lang-markdown", section("x.md")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();

    let got = narrow(&plan, &diffs, &changed(&["a.rs"]));

    assert_eq!(got.plan.specialists(), ["lang-rust".to_owned()]);
    assert_eq!(got.plan.generalists(), ["review-code".to_owned()]);
    assert_eq!(got.diffs.len(), 1);
    assert_eq!(got.diffs["lang-rust"], section("a.rs"));
}

#[test]
fn a_specialist_with_no_diff_given_and_a_generalist_with_no_specialist_stay() {
    let plan = plan_of(r#"{"review-code":["lang-rust"],"review-spec":[]}"#);

    let got = narrow(&plan, &BTreeMap::new(), &changed(&["a.rs"]));

    assert_eq!(got.plan, plan);
    assert!(got.diffs.is_empty());
}

#[test]
fn narrowing_to_no_file_leaves_no_agent_to_run() {
    let plan = plan_of(r#"{"review-code":["lang-rust"]}"#);
    let diffs = [("lang-rust".to_owned(), section("a.rs"))].into();

    let got = narrow(&plan, &diffs, &changed(&["gone.rs"]));

    assert!(got.plan.agents().is_empty());
}

#[test]
fn the_names_of_a_mode_and_its_interdiff_say_what_it_is() {
    let inter = Mode::Interdiff(changed(&["a"]));
    let full = Mode::Full(Why::Unreadable);

    assert_eq!((inter.name(), full.name()), ("interdiff", "full"));
    assert!(inter.interdiff().is_some() && full.interdiff().is_none());
    assert!(full.summary().contains("did not read"));
    assert!(
        Mode::Full(Why::AfterInterdiff)
            .summary()
            .contains("left no open blocking")
    );
}

#[test]
fn carrying_keeps_the_open_findings_of_the_files_not_dispatched_and_requests_changes() {
    let previous = [tracked("a", BLOCKING), tracked("b", "nit")];
    let i = changed(&["b"]).with_carried(&["a"]);
    let mut tracking = Tracking {
        kept: vec![],
        resolved: previous.to_vec(),
        previous: true,
    };
    let mut outcome = ReviewOutcome {
        verdict: "approve".to_owned(),
        summary: "ok.".to_owned(),
        ..ReviewOutcome::default()
    };

    carry(&mut tracking, &mut outcome, &previous, &i);

    assert_eq!(tracking.kept, vec![previous[0].clone()]);
    assert_eq!(tracking.resolved, vec![previous[1].clone()]);
    assert_eq!(outcome.verdict, "request_changes");
    assert!(outcome.interdiff);
    assert_eq!(outcome.findings[0].body, "carried: x");
    assert!(
        outcome
            .summary
            .contains("This is an interdiff round: 1 file(s) dispatched")
    );
}

fn kept_again(path: &str, severity: &str) -> Finding {
    Finding {
        path: path.to_owned(),
        line: 9,
        severity: severity.to_owned(),
        body: "x".to_owned(),
    }
}

#[test]
fn a_finding_kept_again_as_it_stood_at_a_carried_file_is_taken_out_to_be_carried_once() {
    let previous = [tracked("a", BLOCKING), tracked("b", BLOCKING)];
    let i = changed(&["b"]).with_carried(&["a"]);
    let mut found = vec![
        kept_again("a", BLOCKING),
        // At another severity, so it stands as kept now.
        kept_again("a", "nit"),
        kept_again("b", BLOCKING),
    ];

    unkeep_carried(&mut found, &previous, &i);

    assert_eq!(
        found,
        vec![kept_again("a", "nit"), kept_again("b", BLOCKING)]
    );
}

#[test]
fn carrying_lists_a_finding_kept_again_at_another_severity_once() {
    let previous = [tracked("a", BLOCKING)];
    let i = changed(&["b"]).with_carried(&["a"]);
    let mut kept = tracked("a", "nit");
    kept.seen_count = 2;
    let mut tracking = Tracking {
        kept: vec![kept.clone()],
        resolved: vec![],
        previous: true,
    };
    let mut outcome = ReviewOutcome::default();

    carry(&mut tracking, &mut outcome, &previous, &i);

    assert_eq!(tracking.kept, vec![kept]);
    assert!(outcome.findings.is_empty());
    assert_eq!(outcome.verdict, "request_changes");
}

#[test]
fn a_round_that_would_dispatch_no_file_is_a_full_round() {
    let r = round(&[("a", "1"), ("b", "2")]);
    let mode = decide(
        Some(&r),
        &[tracked("a", BLOCKING)],
        true,
        &map(&[("a", "1"), ("b", "2")]),
    );

    assert_eq!(mode, Mode::Full(Why::NothingDispatched));
    assert!(mode.summary().contains("would dispatch no file"));
}
