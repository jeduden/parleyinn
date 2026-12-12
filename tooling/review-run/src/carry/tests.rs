use super::*;

use std::collections::BTreeSet;

use review_gate::BLOCKING;
use testkit::TempDir;

use crate::findings::identity::Fid;

const OLD: &str = "206b0a76a81abb510e53d87ef187e83b5aacbcbb";
const NEW: &str = "316b0a76a81abb510e53d87ef187e83b5aacbcbb";

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn dispatch(rows: &[(&str, &[&str])]) -> Dispatch {
    rows.iter()
        .map(|(g, s)| ((*g).to_owned(), set(s)))
        .collect()
}

fn answer(head: &str, text: &str) -> Answer {
    Answer {
        head: head.to_owned(),
        answer: text.to_owned(),
    }
}

fn full() -> Dispatch {
    dispatch(&[
        ("review-code-deep", &["lang-rust"]),
        ("review-spec-deep", &["spec-eng"]),
        ("review-security-deep", &["security-officer"]),
    ])
}

fn kept() -> Kept {
    Kept {
        head: OLD.to_owned(),
        dispatch: full(),
        answers: full()
            .keys()
            .map(|g| {
                (
                    g.clone(),
                    answer(OLD, &format!("none — nothing to add — {g}")),
                )
            })
            .collect(),
    }
}

fn interdiff(files: &[&str]) -> Interdiff {
    Interdiff {
        dispatch: set(files),
        carried: set(&["docs/old.md"]),
    }
}

fn open(agent: &str, path: &str) -> Tracked {
    Tracked {
        fid: Fid::new(path, vec![], "x"),
        line: 4,
        severity: BLOCKING.to_owned(),
        agent: agent.to_owned(),
        body: "breaks I2".to_owned(),
        first_seen_run: OLD.to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

fn narrowed() -> Dispatch {
    dispatch(&[("review-code-deep", &["lang-rust"])])
}

#[test]
fn a_generalist_with_no_specialist_left_and_no_open_finding_at_a_changed_file_is_carried() {
    let k = kept();

    let got = decide(Ok(&k), &full(), &narrowed(), &interdiff(&["a.rs"]), &[]);

    assert_eq!(
        got.carried.keys().collect::<Vec<_>>(),
        ["review-security-deep", "review-spec-deep"]
    );
    assert_eq!(
        got.carried["review-spec-deep"],
        k.answers["review-spec-deep"]
    );
    assert_eq!(got.handed.keys().collect::<Vec<_>>(), ["review-code-deep"]);
    assert!(got.fallback.is_empty() && got.rerun.is_empty());
    assert_eq!(got.full, full());
}

#[test]
fn a_generalist_with_an_open_finding_of_its_own_at_a_changed_file_runs_with_its_answer() {
    let k = kept();
    let open = [
        open("review-spec-deep", "docs/a.md"),
        open("review-security-deep", "docs/old.md"),
    ];

    let got = decide(
        Ok(&k),
        &full(),
        &narrowed(),
        &interdiff(&["docs/a.md"]),
        &open,
    );

    assert_eq!(got.rerun, ["review-spec-deep"]);
    assert!(got.handed.contains_key("review-spec-deep"));
    // The security generalist's finding is at a file carried, not changed.
    assert_eq!(
        got.carried.keys().collect::<Vec<_>>(),
        ["review-security-deep"]
    );
}

#[test]
fn another_generalist_s_open_finding_at_a_changed_file_does_not_make_one_run() {
    let k = kept();
    let open = [open("review-code-deep", "docs/a.md")];

    let got = decide(
        Ok(&k),
        &full(),
        &narrowed(),
        &interdiff(&["docs/a.md"]),
        &open,
    );

    assert!(got.rerun.is_empty());
    assert_eq!(got.carried.len(), 2);
}

#[test]
fn a_generalist_with_no_usable_answer_runs_normally_and_is_counted_with_why() {
    let mut k = kept();
    k.answers.remove("review-code-deep");
    k.answers.remove("review-spec-deep");
    k.dispatch
        .insert("review-security-deep".to_owned(), set(&["lang-go"]));

    let got = decide(Ok(&k), &full(), &narrowed(), &interdiff(&["a.rs"]), &[]);

    let why: BTreeMap<&str, &str> = got
        .fallback
        .iter()
        .map(|(n, w)| (n.as_str(), w.as_str()))
        .collect();
    assert_eq!(
        why["review-code-deep"],
        "the previous review kept no answer of it"
    );
    assert_eq!(
        why["review-spec-deep"],
        "the previous review kept no answer of it"
    );
    assert_eq!(
        why["review-security-deep"],
        "its specialists are not the previous review's"
    );
    assert!(got.carried.is_empty() && got.handed.is_empty());
}

#[test]
fn no_record_at_all_makes_every_generalist_run_normally() {
    let got = decide(
        Err("it did not read"),
        &full(),
        &narrowed(),
        &interdiff(&["a.rs"]),
        &[],
    );

    assert_eq!(got.fallback.len(), 3);
    assert!(got.fallback.iter().all(|(_, why)| why == "it did not read"));
    assert!(got.carried.is_empty());
}

#[test]
fn restore_puts_back_each_generalist_that_runs_without_a_specialist_and_no_other() {
    let k = kept();
    let open = [open("review-spec-deep", "docs/a.md")];
    let got = decide(
        Ok(&k),
        &full(),
        &narrowed(),
        &interdiff(&["docs/a.md"]),
        &open,
    );
    let mut plan = Plan {
        class: "deep".to_owned(),
        touched: 1,
        dispatch: narrowed(),
    };

    restore(&mut plan, &got);

    assert_eq!(
        plan.generalists(),
        ["review-code-deep", "review-spec-deep"],
        "the carried security generalist stays out"
    );
    assert!(plan.dispatch["review-spec-deep"].is_empty());
    assert_eq!(plan.dispatch["review-code-deep"], set(&["lang-rust"]));
}

#[test]
fn restore_puts_back_a_fallback_generalist() {
    let got = decide(
        Err("none"),
        &full(),
        &narrowed(),
        &interdiff(&["a.rs"]),
        &[],
    );
    let mut plan = Plan {
        class: "deep".to_owned(),
        touched: 1,
        dispatch: narrowed(),
    };

    restore(&mut plan, &got);

    assert_eq!(plan.generalists().len(), 3);
}

#[test]
fn hand_writes_the_answer_of_each_running_generalist_with_the_files_sent() {
    let dir = TempDir::new().unwrap();
    let k = kept();
    let got = decide(
        Ok(&k),
        &full(),
        &narrowed(),
        &interdiff(&["a.rs", "b.rs"]),
        &[],
    );

    hand(dir.path(), &got, &interdiff(&["a.rs", "b.rs"])).unwrap();

    let text =
        fs::read_to_string(dir.path().join(pack::previous_file("review-code-deep"))).unwrap();
    let previous: Previous = serde_json::from_str(&text).unwrap();
    assert_eq!(previous.head, OLD);
    assert_eq!(previous.changed, ["a.rs", "b.rs"]);
    assert_eq!(previous.answer, "none — nothing to add — review-code-deep");
    assert!(
        !dir.path()
            .join(pack::previous_file("review-spec-deep"))
            .exists()
    );
}

#[test]
fn hand_removes_what_an_earlier_round_left_and_clear_does_too() {
    let dir = TempDir::new().unwrap();
    let old = dir.path().join(pack::previous_file("review-spec-deep"));
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, "{}").unwrap();

    hand(dir.path(), &Carrying::default(), &interdiff(&[])).unwrap();
    assert!(!old.exists());

    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, "{}").unwrap();
    clear(dir.path()).unwrap();
    assert!(!old.exists());
    clear(dir.path()).unwrap();
}

#[test]
fn clear_fails_naming_a_directory_that_cannot_be_removed() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(pack::PREVIOUS);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "not a directory").unwrap();

    let e = clear(dir.path()).unwrap_err();

    assert!(e.starts_with("remove "), "{e}");
}

#[test]
fn hand_fails_naming_a_file_that_cannot_be_written() {
    let dir = TempDir::new().unwrap();
    let k = kept();
    let got = decide(Ok(&k), &full(), &narrowed(), &interdiff(&["a.rs"]), &[]);
    let blocked = dir.path().join(pack::PREVIOUS);
    fs::create_dir_all(&blocked).unwrap();
    fs::create_dir_all(blocked.join("review-code-deep.json")).unwrap();
    // `hand` clears the directory first, so make the directory unwritable
    // another way: its parent is a file.
    let file = dir.path().join("file");
    fs::write(&file, "x").unwrap();

    let e = hand(&file, &got, &interdiff(&["a.rs"])).unwrap_err();

    assert!(e.contains("write ") || e.contains("remove "), "{e}");
}

#[test]
fn lines_and_the_summary_name_each_generalist_carried_from_its_head_and_each_fallback() {
    let k = kept();
    let open = [open("review-spec-deep", "docs/a.md")];
    let mut got = decide(
        Ok(&k),
        &full(),
        &narrowed(),
        &interdiff(&["docs/a.md"]),
        &open,
    );
    got.fallback
        .push(("review-code-deep".to_owned(), "none".to_owned()));

    let said = lines(&got);

    assert_eq!(said.len(), 3);
    assert!(said[0].starts_with("review-security-deep (generalist): carried from 206b0a76"));
    assert!(said[1].contains("review-spec-deep (generalist): runs with no specialist"));
    assert!(said[2].contains("runs normally") && said[2].ends_with("none"));
    let sentence = summary(&got);
    assert!(sentence.contains(&format!(
        "1 generalist(s) not run, their answer carried: review-security-deep (carried from {OLD})"
    )));
    assert!(sentence.contains(
        "1 generalist(s) ran normally for want of a usable previous answer: review-code-deep"
    ));
    assert_eq!(summary(&Carrying::default()), "");
}

#[test]
fn keep_holds_the_answers_of_the_generalists_that_ran_and_the_ones_carried() {
    let k = kept();
    let got = decide(Ok(&k), &full(), &narrowed(), &interdiff(&["a.rs"]), &[]);
    let answers: BTreeMap<String, String> = [
        ("review-code-deep".to_owned(), "a — blocking — x".to_owned()),
        ("lang-rust".to_owned(), "a specialist's".to_owned()),
    ]
    .into();

    let kept = keep(NEW, &got, &answers, true);

    assert_eq!(kept.head, NEW);
    assert_eq!(kept.dispatch, full());
    assert_eq!(kept.answers.len(), 3);
    assert_eq!(
        kept.answers["review-code-deep"],
        answer(NEW, "a — blocking — x")
    );
    assert_eq!(kept.answers["review-spec-deep"].head, OLD);
    let incomplete = keep(NEW, &got, &answers, false);
    assert!(incomplete.answers.is_empty());
    assert_eq!(incomplete.dispatch, full());
}

fn write_kept(dir: &Path, kept: &Kept) -> String {
    let path = dir.join("generalists.json");
    fs::write(&path, serde_json::to_string(kept).unwrap()).unwrap();
    path.display().to_string()
}

#[test]
fn read_gives_the_record_of_the_round_s_head() {
    let dir = TempDir::new().unwrap();
    let path = write_kept(dir.path(), &kept());

    assert_eq!(read(&path, OLD).unwrap(), kept());
}

#[test]
fn read_refuses_a_record_that_does_not_read_naming_why() {
    let dir = TempDir::new().unwrap();
    let path = write_kept(dir.path(), &kept());
    let bad = dir.path().join("bad.json");
    fs::write(&bad, "{").unwrap();
    let mut other = kept();
    other
        .answers
        .insert("review-code-deep".to_owned(), answer("zz", "x"));
    let other_path = dir.path().join("other.json");
    fs::write(&other_path, serde_json::to_string(&other).unwrap()).unwrap();
    let big = dir.path().join("big.json");
    fs::write(&big, " ".repeat(MAX_BYTES + 1)).unwrap();

    let missing = read("/nonexistent/generalists.json", OLD).unwrap_err();
    let head = read(&path, NEW).unwrap_err();
    let malformed = read(bad.to_str().unwrap(), OLD).unwrap_err();
    let commit = read(other_path.to_str().unwrap(), OLD).unwrap_err();
    let size = read(big.to_str().unwrap(), OLD).unwrap_err();

    assert!(missing.starts_with("read /nonexistent"), "{missing}");
    assert!(head.contains("is not the round record's"), "{head}");
    assert!(malformed.contains("bad.json"), "{malformed}");
    assert!(
        commit.contains("review-code-deep's head \"zz\" is no commit id"),
        "{commit}"
    );
    assert!(size.contains("past the"), "{size}");
}
