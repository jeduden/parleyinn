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
fn a_merge_of_main_leaves_a_file_s_fingerprint_unchanged() {
    let before = fingerprints(&diff("new", "-1,2 +1,2", "111"));
    let after = fingerprints(&diff("new", "-40,2 +44,2", "999"));
    let edited = fingerprints(&diff("newer", "-1,2 +1,2", "111"));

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
        "interdiff round: 1 file(s) dispatched, 1 not dispatched: a"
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
