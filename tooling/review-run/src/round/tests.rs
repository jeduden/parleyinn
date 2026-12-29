use super::*;

use std::sync::Mutex;

use review_gate::BLOCKING;
use testkit::TempDir;

use crate::findings::identity::Fid;

const HEAD: &str = "206b0a76a81abb510e53d87ef187e83b5aacbcbb";

fn section(path: &str, body: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+{body}\n")
}

fn tracked(path: &str) -> Tracked {
    Tracked {
        fid: Fid::new(path, vec![], "x"),
        line: 4,
        severity: BLOCKING.to_owned(),
        agent: "review-code".to_owned(),
        body: "breaks I4".to_owned(),
        first_seen_run: "h".to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn record(dir: &Path, diff: &str) -> Prior {
    let round = Round::of(HEAD, diff);
    write(dir, "round.json", &serde_json::to_string(&round).unwrap());
    Prior {
        file: dir.join("round.json").display().to_string(),
        ancestor: true,
    }
}

#[test]
fn a_review_with_no_previous_round_is_full_and_keeps_its_digests() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), DIFF, &section("a.rs", "b"));

    let got = choose(dir.path(), None, None, &|_| {});

    assert_eq!(got.mode, Mode::Full(Why::NoPrevious));
    assert!(!got.unreadable);
    assert_eq!(got.now.unwrap().keys().collect::<Vec<_>>(), ["a.rs"]);
}

#[test]
fn a_diff_that_does_not_read_makes_a_full_round_that_is_named_and_counted() {
    let dir = TempDir::new().unwrap();
    let said = Mutex::new(Vec::new());

    let got = choose(dir.path(), None, None, &|l| {
        said.lock().unwrap().push(l.to_owned())
    });

    assert_eq!(got.mode, Mode::Full(Why::Unreadable));
    assert!(got.unreadable && got.now.is_none());
    assert!(said.lock().unwrap()[0].contains("pr.diff"));
}

#[test]
fn a_round_record_that_does_not_read_is_named_and_counted_never_taken_for_none() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), DIFF, &section("a.rs", "b"));
    write(dir.path(), "bad.json", "{");
    let said = Mutex::new(Vec::new());
    let prior = Prior {
        file: dir.path().join("bad.json").display().to_string(),
        ancestor: true,
    };

    let got = choose(dir.path(), Some(&prior), Some(&[tracked("a.rs")]), &|l| {
        said.lock().unwrap().push(l.to_owned());
    });

    assert_eq!(got.mode, Mode::Full(Why::Unreadable));
    assert!(got.unreadable);
    assert!(said.lock().unwrap()[0].contains("round record does not read"));
}

#[test]
fn a_record_that_reads_with_an_open_blocking_finding_makes_an_interdiff_round() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        DIFF,
        &format!("{}{}", section("a.rs", "new"), section("b.rs", "same")),
    );
    let prior = record(
        dir.path(),
        &format!("{}{}", section("a.rs", "old"), section("b.rs", "same")),
    );

    let got = choose(dir.path(), Some(&prior), Some(&[tracked("a.rs")]), &|_| {});

    let Mode::Interdiff(i) = got.mode else {
        panic!("a full round");
    };
    assert_eq!(i.dispatch, ["a.rs".to_owned()].into());
    assert_eq!(i.carried, ["b.rs".to_owned()].into());
    assert!(!got.unreadable);
    let none = choose(dir.path(), Some(&prior), Some(&[]), &|_| {});
    assert_eq!(none.mode, Mode::Full(Why::NoOpenBlocking));
    assert!(!none.unreadable);
}

#[test]
fn a_record_with_no_previous_findings_is_a_full_round_that_is_named_and_counted() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), DIFF, &section("a.rs", "new"));
    let prior = record(dir.path(), &section("a.rs", "old"));
    let said = Mutex::new(Vec::new());

    let got = choose(dir.path(), Some(&prior), None, &|l| {
        said.lock().unwrap().push(l.to_owned());
    });

    assert_eq!(got.mode, Mode::Full(Why::Unreadable));
    assert!(got.unreadable && got.now.is_some());
    assert!(said.lock().unwrap()[0].contains("no previous findings"));
}

#[test]
fn a_record_names_a_commit_and_fits_the_cap_or_it_does_not_read() {
    let dir = TempDir::new().unwrap();
    let at = |name: &str, text: &str| {
        write(dir.path(), name, text);
        read(&dir.path().join(name).display().to_string())
    };

    assert_eq!(
        at(
            "ok.json",
            &format!("{{\"head\":\"{HEAD}\",\"files\":{{}}}}")
        )
        .unwrap()
        .head,
        HEAD
    );
    assert!(
        at("head.json", "{\"head\":\"main\",\"files\":{}}")
            .unwrap_err()
            .contains("no commit id")
    );
    assert!(
        at("big.json", &" ".repeat(MAX_BYTES + 1))
            .unwrap_err()
            .contains("past the")
    );
    assert!(at("no.json", "[]").unwrap_err().contains("malformed round"));
    assert!(
        read(&dir.path().join("none.json").display().to_string())
            .unwrap_err()
            .starts_with("read ")
    );
}

fn review(dir: &Path) -> Plan {
    write(
        dir,
        "review/diffs/lang-rust.diff",
        &format!("{}{}", section("a.rs", "x"), section("b.rs", "y")),
    );
    write(
        dir,
        "review/diffs/lang-toml.diff",
        &section("Cargo.toml", "z"),
    );
    write(dir, "review/context/lang-rust.md", "context\n");
    write(dir, "review/context/lang-toml.md", "context\n");
    Plan {
        class: "standard".to_owned(),
        touched: 0,
        dispatch: crate::plan::parse_dispatch(r#"{"review-code":["lang-rust","lang-toml"]}"#)
            .unwrap(),
    }
}

fn changed(paths: &[&str]) -> Interdiff {
    Interdiff {
        dispatch: paths.iter().map(|p| (*p).to_owned()).collect(),
        carried: BTreeSet::new(),
    }
}

use std::collections::BTreeSet;

#[test]
fn an_interdiff_round_narrows_each_diff_and_tells_its_specialists_the_findings_to_check_again() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    let open = [tracked("a.rs"), tracked("Cargo.toml")];

    let got = apply(dir.path(), &plan, &changed(&["a.rs"]), &open, &|_| {}).unwrap();

    assert_eq!(got.plan.specialists(), ["lang-rust".to_owned()]);
    let diff = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    assert_eq!(diff, section("a.rs", "x"));
    let context = fs::read_to_string(dir.path().join("review/context/lang-rust.md")).unwrap();
    assert!(context.contains("`a.rs:4` (blocking): breaks I4"));
    assert!(!context.contains("Cargo.toml"));
    // The specialist left out keeps its files as the bundle wrote them.
    let toml = fs::read_to_string(dir.path().join("review/diffs/lang-toml.diff")).unwrap();
    assert_eq!(toml, section("Cargo.toml", "z"));

    put_back(&got.restore).unwrap();

    let diff = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    assert!(diff.contains("b.rs"));
    let context = fs::read_to_string(dir.path().join("review/context/lang-rust.md")).unwrap();
    assert_eq!(context, "context\n");
}

#[test]
fn a_specialist_with_no_finding_to_check_again_or_no_context_is_given_no_note() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    fs::remove_file(dir.path().join("review/context/lang-rust.md")).unwrap();

    let got = apply(
        dir.path(),
        &plan,
        &changed(&["a.rs"]),
        &[tracked("a.rs")],
        &|_| {},
    )
    .unwrap();

    assert!(!dir.path().join("review/context/lang-rust.md").exists());
    let got2 = apply(dir.path(), &plan, &changed(&["Cargo.toml"]), &[], &|_| {}).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("review/context/lang-toml.md")).unwrap(),
        "context\n"
    );
    assert_eq!(got.restore.len(), 1);
    assert_eq!(got2.restore.len(), 1);
}

#[test]
fn a_diff_that_does_not_read_is_named_and_its_specialist_stays() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    fs::remove_file(dir.path().join("review/diffs/lang-toml.diff")).unwrap();
    let said = Mutex::new(Vec::new());

    let got = apply(dir.path(), &plan, &changed(&["a.rs"]), &[], &|l| {
        said.lock().unwrap().push(l.to_owned());
    })
    .unwrap();

    assert_eq!(got.plan.specialists().len(), 2);
    assert!(said.lock().unwrap()[0].contains("lang-toml.diff"));
}

#[test]
fn a_file_that_cannot_be_written_or_put_back_is_an_error() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("none/x");
    let mut restore = Vec::new();

    assert!(
        replace(&missing, "t", &mut restore)
            .unwrap_err()
            .starts_with("read ")
    );
    write(dir.path(), "dir/f", "t");
    let target = dir.path().join("dir");
    assert!(replace(&target, "t", &mut restore).is_err());
    assert!(append(&missing, "t", &mut restore).is_err());
    assert!(
        put_back(&[(missing, "t".to_owned())])
            .unwrap_err()
            .starts_with("write ")
    );
}

#[test]
fn the_findings_on_a_file_the_pull_request_dropped_go_to_the_specialists_of_the_round() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    let open = [tracked("gone.rs"), tracked("Cargo.toml")];

    let got = apply(
        dir.path(),
        &plan,
        &changed(&["a.rs", "gone.rs"]),
        &open,
        &|_| {},
    )
    .unwrap();

    assert_eq!(got.plan.specialists(), ["lang-rust".to_owned()]);
    assert!(got.orphaned.is_empty());
    let context = fs::read_to_string(dir.path().join("review/context/lang-rust.md")).unwrap();
    assert!(context.contains("`gone.rs:4` (blocking): breaks I4"));
    assert!(context.contains("no longer changes"));
    assert!(!context.contains("Cargo.toml"));
}

#[test]
fn a_dropped_file_no_specialist_runs_for_has_its_findings_named_as_orphaned() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    let open = [tracked("gone.rs"), tracked("other.rs")];

    let got = apply(dir.path(), &plan, &changed(&["gone.rs"]), &open, &|_| {}).unwrap();

    assert!(got.plan.specialists().is_empty());
    assert_eq!(got.orphaned, ["gone.rs".to_owned()].into());
    let context = fs::read_to_string(dir.path().join("review/context/lang-rust.md")).unwrap();
    assert_eq!(context, "context\n");
}

#[test]
fn an_interdiff_round_carries_the_findings_on_a_dropped_file_it_cannot_dispatch() {
    let dir = TempDir::new().unwrap();
    let mut plan = review(dir.path());
    write(dir.path(), DIFF, &section("a.rs", "x"));
    let prior = record(
        dir.path(),
        &format!("{}{}", section("a.rs", "x"), section("gone.rs", "y")),
    );

    let got = of(
        dir.path(),
        Some(&prior),
        &mut plan,
        Some(&[tracked("gone.rs")]),
        &Rulings::default(),
        None,
        &|_| {},
    )
    .unwrap();

    let Mode::Interdiff(i) = got.mode else {
        panic!("a full round");
    };
    assert_eq!(i.carried, ["a.rs".to_owned(), "gone.rs".to_owned()].into());
    assert!(i.dispatch.is_empty());
}

#[test]
fn a_specialist_with_findings_to_check_again_and_no_context_has_them_named_and_carried() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    fs::remove_file(dir.path().join("review/context/lang-rust.md")).unwrap();
    let said = Mutex::new(Vec::new());

    let got = apply(
        dir.path(),
        &plan,
        &changed(&["a.rs"]),
        &[tracked("a.rs")],
        &|l| said.lock().unwrap().push(l.to_owned()),
    )
    .unwrap();

    assert_eq!(got.orphaned, ["a.rs".to_owned()].into());
    let said = said.lock().unwrap();
    assert!(
        said[0].ends_with(
            "lang-rust.md is missing, so lang-rust is not told the findings to check again: \
             carried"
        ),
        "{said:?}"
    );
}

#[test]
fn a_write_that_fails_part_way_puts_back_the_diffs_it_narrowed() {
    let dir = TempDir::new().unwrap();
    let plan = review(dir.path());
    let before = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    // A context that does not read fails the round after its diff is narrowed.
    fs::write(dir.path().join("review/context/lang-rust.md"), [0xff, 0xfe]).unwrap();

    let err = apply(
        dir.path(),
        &plan,
        &changed(&["a.rs"]),
        &[tracked("a.rs")],
        &|_| {},
    )
    .unwrap_err();

    assert!(err.starts_with("read "), "{err}");
    let after = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    assert_eq!(after, before);
}

#[test]
fn a_write_that_fails_and_cannot_be_put_back_says_both() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("none/x");

    let said = undo(&[(missing, "t".to_owned())], "read c: bad".to_owned());

    assert!(said.starts_with("read c: bad; and the files could not be put back: write "));
    assert_eq!(undo(&[], "e".to_owned()), "e");
}

#[test]
fn a_round_following_an_interdiff_round_is_full_and_says_whether_a_record_did_not_read() {
    let dir = TempDir::new().unwrap();
    let mut plan = review(dir.path());
    write(dir.path(), DIFF, &section("a.rs", "b"));

    for unreadable in [false, true] {
        let none = Rulings::default();
        let after = Some(unreadable);
        let got = of(dir.path(), None, &mut plan, None, &none, after, &|_| {}).unwrap();

        assert_eq!(got.mode, Mode::Full(Why::AfterInterdiff));
        assert_eq!(got.unreadable, unreadable);
        assert_eq!(got.now.unwrap().keys().collect::<Vec<_>>(), ["a.rs"]);
        assert!(got.restore.is_empty());
    }
}

/// A file that reads and cannot be written, as root and others find it.
#[cfg(target_os = "linux")]
#[test]
fn a_file_that_reads_but_cannot_be_written_is_an_error_naming_the_write() {
    let mut restore = Vec::new();

    let err = replace(Path::new("/proc/self/status"), "t", &mut restore).unwrap_err();

    assert!(err.starts_with("write /proc/self/status: "), "{err}");
    assert!(restore.is_empty());
}

#[test]
fn a_record_whose_files_are_all_unchanged_makes_a_full_round_that_says_so() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), DIFF, &section("a.rs", "same"));
    let prior = record(dir.path(), &section("a.rs", "same"));
    let said = Mutex::new(Vec::new());

    let got = choose(dir.path(), Some(&prior), Some(&[tracked("a.rs")]), &|l| {
        said.lock().unwrap().push(l.to_owned());
    });

    assert_eq!(got.mode, Mode::Full(Why::NothingDispatched));
    assert!(!got.unreadable);
    assert!(said.lock().unwrap()[0].contains("would dispatch no file"));
}

#[test]
fn an_interdiff_round_left_with_no_specialist_and_nothing_to_carry_is_a_full_round() {
    let dir = TempDir::new().unwrap();
    let mut plan = review(dir.path());
    let whole = plan.clone();
    write(dir.path(), DIFF, &section("a.rs", "x"));
    let prior = record(
        dir.path(),
        &format!("{}{}", section("a.rs", "x"), section("gone.rs", "y")),
    );
    let said = Mutex::new(Vec::new());

    let got = of(
        dir.path(),
        Some(&prior),
        &mut plan,
        Some(&[tracked("a.rs")]),
        &Rulings::default(),
        None,
        &|l| said.lock().unwrap().push(l.to_owned()),
    )
    .unwrap();

    assert_eq!(got.mode, Mode::Full(Why::NothingDispatched));
    assert_eq!(plan, whole, "the plan stays whole");
    assert!(got.restore.is_empty());
    assert!(said.lock().unwrap()[0].contains("would dispatch no file"));
    let diff = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    assert!(diff.contains("b.rs"), "the diff stays whole");
}

/// A stakeholder ruling on `found`.
fn ruling_on(found: &Tracked) -> Rulings {
    let body = format!(
        "ruling: {} accepted — it may stand",
        found.handle().unwrap()
    );
    let comment = serde_json::json!({"at": "2026-01-01T00:00:00Z", "body": body});
    Rulings::parse(&serde_json::json!({"comments": [comment], "refused": 0}).to_string()).unwrap()
}

#[test]
fn a_previous_review_whose_every_blocking_finding_a_ruling_settled_makes_a_full_round() {
    let dir = TempDir::new().unwrap();
    let mut plan = review(dir.path());
    let whole = plan.clone();
    write(dir.path(), DIFF, &section("a.rs", "new"));
    let prior = record(dir.path(), &section("a.rs", "old"));
    let found = [tracked("a.rs")];

    let got = of(
        dir.path(),
        Some(&prior),
        &mut plan,
        Some(&found),
        &ruling_on(&found[0]),
        None,
        &|_| {},
    )
    .unwrap();

    assert_eq!(got.mode, Mode::Full(Why::NoOpenBlocking));
    assert!(!got.unreadable && got.restore.is_empty());
    assert_eq!(plan, whole);
}

#[test]
fn a_ruling_changes_nothing_an_interdiff_round_carries_or_tells_its_specialists() {
    let (a, b) = (tracked("a.rs"), tracked("b.rs"));
    let mut seen = Vec::new();
    // One finding is on a file the round dispatches, one on a file it
    // carries: a ruling on either leaves the other to hold the round.
    for rulings in [Rulings::default(), ruling_on(&a), ruling_on(&b)] {
        let dir = TempDir::new().unwrap();
        let mut plan = review(dir.path());
        let diff = |a: &str| format!("{}{}", section("a.rs", a), section("b.rs", "y"));
        write(dir.path(), DIFF, &diff("x"));
        let prior = record(dir.path(), &diff("old"));

        let got = of(
            dir.path(),
            Some(&prior),
            &mut plan,
            Some(&[a.clone(), b.clone()]),
            &rulings,
            None,
            &|_| {},
        )
        .unwrap();

        let context = fs::read_to_string(dir.path().join("review/context/lang-rust.md")).unwrap();
        assert!(
            context.contains("`a.rs:4` (blocking): breaks I4"),
            "{context}"
        );
        seen.push((got.mode, plan, context));
    }

    assert_eq!(seen[0].0.name(), "interdiff");
    assert_eq!(seen[1], seen[0]);
    assert_eq!(seen[2], seen[0]);
}
