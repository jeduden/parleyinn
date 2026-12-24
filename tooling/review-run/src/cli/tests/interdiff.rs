//! The command across rounds (ENG-47): a review given the previous
//! round's record reads only the files whose diff changed, carries the
//! findings on the others, says its mode, and follows an interdiff round
//! that leaves nothing blocking with a full round in the same run.

use super::rulings::ruled;
use super::*;

use crate::findings::Tracked;
use crate::findings::identity::Fid;
use crate::interdiff::Round;

fn section(path: &str, body: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+{body}\n")
}

fn blocking(path: &str) -> Tracked {
    Tracked {
        fid: Fid::new(path, vec![], "a long line hides a bug"),
        line: 3,
        severity: "blocking".to_owned(),
        agent: "review-code".to_owned(),
        body: "a long line hides a bug".to_owned(),
        first_seen_run: HEAD.to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

/// A work directory whose specialists hold diffs: lang-rust `src/a.rs`
/// and `src/c.rs`, test-engineer-unit `src/b.rs`, each changed to
/// `new` now; the contexts exist.
fn changed(dir: &Path) {
    let rust = format!(
        "{}{}",
        section("src/a.rs", "new"),
        section("src/c.rs", "same")
    );
    for (name, diff) in [
        ("lang-rust", rust.clone()),
        ("test-engineer-unit", section("src/b.rs", "same")),
    ] {
        fs::create_dir_all(dir.join("review/diffs")).unwrap();
        fs::write(dir.join(format!("review/diffs/{name}.diff")), diff).unwrap();
        fs::create_dir_all(dir.join("review/context")).unwrap();
        fs::write(dir.join(format!("review/context/{name}.md")), "context\n").unwrap();
    }
    let all = format!("{rust}{}", section("src/b.rs", "same"));
    fs::write(dir.join("pr.diff"), all).unwrap();
}

/// The previous review's files in `dir`: its findings, a blocking one on
/// each of `on`, and its round, which saw `src/a.rs` as `old`.
fn previous(dir: &Path, on: &[&str]) -> (String, String) {
    let found: Vec<Tracked> = on.iter().map(|p| blocking(p)).collect();
    let findings = dir.join("findings.json");
    fs::write(&findings, serde_json::to_string(&found).unwrap()).unwrap();
    let before = format!(
        "{}{}{}",
        section("src/a.rs", "old"),
        section("src/c.rs", "same"),
        section("src/b.rs", "same")
    );
    let round = dir.join("round.json");
    fs::write(
        &round,
        serde_json::to_string(&Round::of(HEAD, &before)).unwrap(),
    )
    .unwrap();

    (
        format!("--previous={}", findings.display()),
        format!("--round={}", round.display()),
    )
}

fn round_review(
    dir: &Path,
    prior: &(String, String),
    ancestor: &str,
    script: fn(&review_eval::host::Command) -> Result<review_eval::host::Output, String>,
) -> (FakeHost, String, String) {
    let host = FakeHost::new(script);
    let ancestor = format!("--round-ancestor={ancestor}");
    let summary = format!("--summary={}", dir.join("summary.md").display());
    let (code, out, err) = run_with(
        &host,
        dir,
        &[
            &prior.0,
            &prior.1,
            &ancestor,
            &summary,
            "--breaker-fraction=1",
        ],
    );
    assert_eq!(code, EXIT_OK, "{err}");

    (host, out, err)
}

#[test]
fn an_interdiff_round_runs_the_changed_files_carries_the_rest_and_never_approves() {
    let dir = workdir();
    changed(dir.path());
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), &["src/b.rs"]);

    let (host, out, err) = round_review(dir.path(), &prior, "yes", fake::either);

    assert!(
        out.starts_with("verdict=request_changes\nround=interdiff\nround_unreadable=0\n"),
        "{out}"
    );
    let mut ran = host.agents();
    ran.sort();
    assert_eq!(ran, ["lang-rust", "review-code"], "{err}");
    let outcome = read(dir.path(), OUTCOME);
    assert_eq!(outcome["interdiff"], true);
    let carried: Vec<&str> = outcome["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["path"] == "src/b.rs")
        .map(|f| f["body"].as_str().unwrap())
        .collect();
    let handle = blocking("src/b.rs").fid.handle();
    assert_eq!(
        carried,
        [format!("[{handle}] carried: a long line hides a bug")]
    );
    let kept = read(dir.path(), crate::findings::FINDINGS);
    assert!(
        kept.as_array()
            .unwrap()
            .iter()
            .any(|t| t["fid"]["path"] == "src/b.rs")
    );
    let round = read(dir.path(), crate::interdiff::ROUND);
    assert_eq!(round["head"], HEAD);
    assert_eq!(round["files"].as_object().unwrap().len(), 3);
    let summary = fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains(
            "interdiff round: 1 file(s) dispatched, 2 not dispatched: \"src/b.rs\", \"src/c.rs\""
        ),
        "{summary}"
    );
    let narrowed = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    assert!(!narrowed.contains("src/c.rs"));
}

#[test]
fn an_interdiff_round_with_nothing_blocking_is_followed_by_a_full_round_of_the_head() {
    let dir = workdir();
    changed(dir.path());
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), &["src/a.rs"]);

    let (host, out, err) = round_review(dir.path(), &prior, "yes", fake::either);

    assert!(
        out.starts_with("verdict=approve\nround=full\nround_unreadable=0\n"),
        "{out}"
    );
    assert_eq!(host.agents().len(), 2 + 3, "{err}");
    assert!(err.contains("a full round of this head follows"), "{err}");
    let outcome = read(dir.path(), OUTCOME);
    assert!(outcome.get("interdiff").is_none());
    let whole = fs::read_to_string(dir.path().join("review/diffs/lang-rust.diff")).unwrap();
    assert!(whole.contains("src/c.rs"));
    let context = fs::read_to_string(dir.path().join("review/context/lang-rust.md")).unwrap();
    assert_eq!(context, "context\n");
    let spent = read(dir.path(), "review/spend.json")["spent_usd"]
        .as_f64()
        .unwrap();
    assert!((spent - 0.05).abs() < 1e-9, "{spent}");
    let summary = fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains("interdiff round: 1 file(s) dispatched"),
        "{summary}"
    );
    assert!(
        summary.contains("full round: the interdiff round left no open blocking finding"),
        "{summary}"
    );
}

/// Reviews a pull request whose previous review left a blocking finding
/// on each of `on`, a stakeholder ruling having settled the one on
/// `src/b.rs` since: its work directory, how many agents ran, what it
/// printed and what it added to the job summary.
fn after_a_ruling(on: &[&str]) -> (TempDir, usize, String, String) {
    let dir = workdir();
    changed(dir.path());
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), on);
    let rulings = ruled(hold.path(), &blocking("src/b.rs").fid.handle());
    let summary = dir.path().join("summary.md");
    let to = format!("--summary={}", summary.display());
    let host = FakeHost::new(fake::either);
    let extra = [&prior.0, &prior.1, "--round-ancestor=yes", &rulings, &to];

    let (code, out, err) = run_with(&host, dir.path(), &extra);

    assert_eq!(code, EXIT_OK, "{err}");
    let summary = fs::read_to_string(summary).unwrap();
    (dir, host.agents().len(), out, summary)
}

#[test]
fn a_previous_review_whose_only_blocking_finding_a_ruling_settled_goes_straight_to_a_full_round() {
    let (_, ran, out, summary) = after_a_ruling(&["src/b.rs"]);

    assert!(
        out.starts_with("verdict=approve\nround=full\nround_unreadable=0\n"),
        "{out}"
    );
    assert_eq!(ran, 3, "the full round's agents alone: {summary}");
    assert!(
        summary.contains("full round: the previous review left no open blocking finding"),
        "{summary}"
    );
}

#[test]
fn an_interdiff_round_that_leaves_only_a_ruled_finding_carried_is_followed_by_its_full_round() {
    // The one on `src/a.rs` is open, and no agent raises it again.
    let (_, ran, out, summary) = after_a_ruling(&["src/a.rs", "src/b.rs"]);

    assert!(out.starts_with("verdict=approve\nround=full\n"), "{out}");
    assert_eq!(ran, 2 + 3, "{summary}");
    for said in [
        "interdiff round: 1 file(s) dispatched",
        "full round: the interdiff round left no open blocking finding",
    ] {
        assert!(summary.contains(said), "{summary}");
    }
}

#[test]
fn an_interdiff_round_carries_a_ruled_finding_like_any_other_and_lists_it_settled() {
    let (dir, ran, out, _) = after_a_ruling(&["src/b.rs", "src/c.rs"]);

    assert!(
        out.starts_with("verdict=request_changes\nround=interdiff\n"),
        "{out}"
    );
    assert!(out.contains("\nsettled=1\n"), "{out}");
    assert_eq!(ran, 2);
    let outcome = read(dir.path(), OUTCOME);
    let carried: Vec<(&str, &str)> = outcome["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["path"] != "src/a.rs")
        .map(|f| (f["severity"].as_str().unwrap(), f["body"].as_str().unwrap()))
        .collect();
    let [b, c] = ["src/b.rs", "src/c.rs"].map(|path| blocking(path).fid.handle());
    let settled = format!(
        "[{b}] settled, rejected by a stakeholder ruling: carried: a long line hides a bug"
    );
    let open = format!("[{c}] carried: a long line hides a bug");
    assert_eq!(
        carried,
        [("nit", settled.as_str()), ("blocking", open.as_str())]
    );
    // Kept as it was found, so the next review has both to carry.
    let kept: Vec<Tracked> =
        serde_json::from_value(read(dir.path(), crate::findings::FINDINGS)).unwrap();
    for path in ["src/b.rs", "src/c.rs"] {
        let t = kept.iter().find(|t| t.fid.path == path).unwrap();
        assert_eq!(*t, blocking(path));
    }
}

#[test]
fn a_previous_head_that_is_no_ancestor_is_a_full_round_and_says_so() {
    let dir = workdir();
    changed(dir.path());
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), &["src/b.rs"]);

    let (host, out, _) = round_review(dir.path(), &prior, "no", fake::either);

    assert!(
        out.starts_with("verdict=approve\nround=full\nround_unreadable=0\n"),
        "{out}"
    );
    assert_eq!(host.agents().len(), 3);
    let summary = fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains("full round: the previous head is not an ancestor"),
        "{summary}"
    );
}

#[test]
fn a_round_record_that_does_not_read_is_named_counted_and_makes_a_full_round() {
    let dir = workdir();
    changed(dir.path());
    let hold = TempDir::new().unwrap();
    let mut prior = previous(hold.path(), &["src/b.rs"]);
    let bad = hold.path().join("bad.json");
    fs::write(&bad, "{").unwrap();
    prior.1 = format!("--round={}", bad.display());

    let (host, out, err) = round_review(dir.path(), &prior, "yes", fake::either);

    assert!(out.contains("\nround=full\nround_unreadable=1\n"), "{out}");
    assert_eq!(host.agents().len(), 3);
    assert!(err.contains("round record does not read"), "{err}");
}

#[test]
fn a_review_with_no_diff_or_no_head_keeps_an_empty_round_and_says_so() {
    let dir = workdir();
    fs::remove_file(dir.path().join("pr.diff")).unwrap();
    let host = FakeHost::new(fake::either);

    let (code, out, err) = run_with(&host, dir.path(), &[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.contains("\nround=full\nround_unreadable=1\n"), "{out}");
    let kept =
        crate::round::read(&dir.path().join(crate::interdiff::ROUND).to_string_lossy()).unwrap();
    assert!(kept.files.is_empty(), "{kept:?}");
    assert!(err.contains("pr.diff"), "{err}");
    let headless = workdir();

    let (code, out, err) = run_headed(&host, headless.path(), &[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.contains("round_unreadable=1"), "{out}");
    assert!(err.contains("round record kept has no digests"), "{err}");
    let kept = crate::round::read(
        &headless
            .path()
            .join(crate::interdiff::ROUND)
            .to_string_lossy(),
    )
    .unwrap();
    assert!(kept.files.is_empty(), "{kept:?}");
    assert_eq!(kept.head, "0".repeat(40));
}

#[test]
fn the_flags_of_a_previous_round_are_given_together_and_say_yes_or_no() {
    let host = FakeHost::new(fake::either);
    let dir = workdir();
    for (extra, want) in [
        (vec!["--round=r.json"], "given together"),
        (vec!["--round-ancestor=yes"], "given together"),
        (
            vec!["--round=r.json", "--round-ancestor=maybe"],
            "neither yes nor no",
        ),
    ] {
        let (code, _, err) = run_with(&host, dir.path(), &extra);
        assert_eq!(code, EXIT_USAGE, "{err}");
        assert!(err.contains(want), "{err}");
    }
}

#[test]
fn a_review_that_did_not_complete_its_agents_keeps_a_round_with_no_digests_and_says_so() {
    let dir = workdir();
    let host = FakeHost::new(fake::either);

    let (code, out, err) = run_with(&host, dir.path(), &["--spent-before", "5"]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.contains("\nround_unreadable=1\n"), "{out}");
    assert!(err.contains("did not complete its agents"), "{err}");
    let kept =
        crate::round::read(&dir.path().join(crate::interdiff::ROUND).to_string_lossy()).unwrap();
    assert_eq!(kept.head, HEAD);
    assert!(kept.files.is_empty(), "{kept:?}");
}

#[test]
fn the_next_review_after_one_cut_off_by_the_cap_is_a_full_round_not_an_interdiff_one() {
    let first = workdir();
    changed(first.path());
    let host = FakeHost::new(fake::either);
    run_with(&host, first.path(), &["--spent-before", "5"]);
    let hold = TempDir::new().unwrap();
    let kept = fs::read_to_string(first.path().join(crate::interdiff::ROUND)).unwrap();
    fs::write(hold.path().join("round.json"), kept).unwrap();
    let notices = fs::read_to_string(first.path().join(crate::findings::FINDINGS)).unwrap();
    fs::write(hold.path().join("findings.json"), notices).unwrap();
    let prior = (
        format!("--previous={}", hold.path().join("findings.json").display()),
        format!("--round={}", hold.path().join("round.json").display()),
    );
    let dir = workdir();
    changed(dir.path());

    let (host, out, err) = round_review(dir.path(), &prior, "yes", fake::either);

    assert!(out.contains("\nround=full\n"), "{out}");
    assert_eq!(host.agents().len(), 3, "{err}");
    let summary = fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains("full round: the previous review kept no digests"),
        "{summary}"
    );
}
