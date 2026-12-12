//! The command across rounds, for each generalist's answer (ENG-47): an
//! interdiff round carries the answer of a generalist none of whose
//! specialists it dispatches, hands the answer to one that runs, and
//! runs normally, named and counted, one with no answer to carry.

use super::*;

use crate::carry::{Answer, Kept};
use crate::findings::Tracked;
use crate::findings::identity::Fid;
use crate::interdiff::Round;

const BEFORE: &str = "206b0a76a81abb510e53d87ef187e83b5aacbcbb";
const SPEC: &str = "srs-review-requirements";

fn section(path: &str, body: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+{body}\n")
}

/// A work directory of two generalists: `review-code` over lang-rust,
/// whose `src/a.rs` changed, and `review-spec` over a section
/// specialist, whose `docs/x.md` did not.
fn two() -> TempDir {
    let dir = workdir();
    fs::write(
        dir.path().join("review/dispatch.json"),
        format!(r#"{{"review-code": ["lang-rust"], "review-spec": ["{SPEC}"]}}"#),
    )
    .unwrap();
    for name in [SPEC, "review-spec"] {
        fake::define(dir.path(), name, 20);
    }
    let diffs = [
        ("lang-rust", "src/a.rs", "new"),
        (SPEC, "docs/x.md", "same"),
    ];
    for (name, path, body) in diffs {
        fs::write(
            dir.path().join(format!("review/diffs/{name}.diff")),
            section(path, body),
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("review/context")).unwrap();
        fs::write(
            dir.path().join(format!("review/context/{name}.md")),
            "context\n",
        )
        .unwrap();
    }
    fs::write(
        dir.path().join("pr.diff"),
        format!(
            "{}{}",
            section("src/a.rs", "new"),
            section("docs/x.md", "same")
        ),
    )
    .unwrap();
    dir
}

fn spec_finding() -> Tracked {
    Tracked {
        fid: Fid::new("docs/x.md", vec![], "a gap in the spec"),
        line: 2,
        severity: "blocking".to_owned(),
        agent: "review-spec".to_owned(),
        body: "a gap in the spec".to_owned(),
        first_seen_run: BEFORE.to_owned(),
        seen_count: 1,
        blocking_streak: 1,
        file: None,
    }
}

/// The previous review's files in `hold`: a blocking finding of
/// `review-spec` at `docs/x.md`, the round that saw `src/a.rs` as `old`,
/// and, when `answers`, the generalists' answers; the arguments naming
/// them.
fn previous(hold: &Path, answers: Option<&str>) -> Vec<String> {
    let findings = hold.join("findings.json");
    fs::write(&findings, serde_json::to_string(&[spec_finding()]).unwrap()).unwrap();
    let before = format!(
        "{}{}",
        section("src/a.rs", "old"),
        section("docs/x.md", "same")
    );
    let round = hold.join("round.json");
    fs::write(
        &round,
        serde_json::to_string(&Round::of(BEFORE, &before)).unwrap(),
    )
    .unwrap();
    let mut list = vec![
        format!("--previous={}", findings.display()),
        format!("--round={}", round.display()),
        "--round-ancestor=yes".to_owned(),
    ];
    if let Some(text) = answers {
        let kept = Kept {
            head: BEFORE.to_owned(),
            dispatch: serde_json::from_str(&format!(
                r#"{{"review-code": ["lang-rust"], "review-spec": ["{SPEC}"]}}"#
            ))
            .unwrap(),
            answers: ["review-code", "review-spec"]
                .map(|g| {
                    (
                        g.to_owned(),
                        Answer {
                            head: BEFORE.to_owned(),
                            answer: format!("{text} {g}"),
                        },
                    )
                })
                .into(),
        };
        let file = hold.join("generalists.json");
        fs::write(&file, serde_json::to_string(&kept).unwrap()).unwrap();
        list.push(format!("--carry={}", file.display()));
    }
    list
}

fn review_with(dir: &Path, prior: &[String]) -> (FakeHost, String, String) {
    let host = FakeHost::new(fake::either);
    let mut extra: Vec<&str> = prior.iter().map(String::as_str).collect();
    extra.push("--breaker-fraction=1");
    let summary = format!("--summary={}", dir.join("summary.md").display());
    extra.push(&summary);
    let (code, out, err) = run_with(&host, dir, &extra);
    assert_eq!(code, EXIT_OK, "{err}");

    (host, out, err)
}

#[test]
fn a_generalist_with_no_specialist_dispatched_is_carried_and_the_one_that_runs_is_handed_its_answer()
 {
    let dir = two();
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), Some("none — nothing to add —"));

    let (host, out, err) = review_with(dir.path(), &prior);

    let mut ran = host.agents();
    ran.sort();
    assert_eq!(ran, ["lang-rust", "review-code"], "{err}");
    assert!(
        out.starts_with("verdict=request_changes\nround=interdiff\nround_unreadable=0\ncarried=1\ncarry_fallback=0\n"),
        "{out}"
    );
    assert!(
        err.contains(&format!("review-spec (generalist): carried from {BEFORE}")),
        "{err}"
    );
    let pack = fs::read_to_string(dir.path().join("review/packs/review-code.md")).unwrap();
    assert!(
        pack.contains(&format!("## Your answer on the previous head {BEFORE}")),
        "{pack}"
    );
    assert!(
        pack.contains("none — nothing to add — review-code"),
        "{pack}"
    );
    let outcome = read(dir.path(), OUTCOME);
    assert_eq!(outcome["verdict"], "request_changes");
    assert!(
        outcome["summary"]
            .as_str()
            .unwrap()
            .contains(&format!("review-spec (carried from {BEFORE})")),
        "{outcome}"
    );
    let consulted = read(dir.path(), "review/consulted.json");
    assert!(
        !consulted.to_string().contains("review-spec"),
        "{consulted}"
    );
    let summary = fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains("1 generalist(s) not run, their answer carried"),
        "{summary}"
    );
    // What the next review reads: the full dispatch and each answer, the
    // carried one still of its own head.
    let kept = read(dir.path(), crate::carry::CARRY);
    assert_eq!(kept["head"], HEAD);
    assert_eq!(kept["answers"]["review-spec"]["head"], BEFORE);
    assert_eq!(kept["answers"]["review-code"]["head"], HEAD);
    assert_eq!(kept["dispatch"]["review-spec"][0], SPEC);
    // Its open finding stands as it stood.
    let carried: Vec<&str> = outcome["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["path"] == "docs/x.md")
        .map(|f| f["body"].as_str().unwrap())
        .collect();
    assert_eq!(carried, ["carried: a gap in the spec"]);
}

#[test]
fn a_carried_answer_never_turns_a_request_for_changes_into_an_approval() {
    let dir = two();
    let hold = TempDir::new().unwrap();
    // Every answer kept is a clean one, and the review's own agents
    // report nothing blocking.
    let prior = previous(hold.path(), Some("none — nothing to add —"));

    let (_, out, _) = review_with(dir.path(), &prior);

    assert!(out.starts_with("verdict=request_changes\n"), "{out}");
    let outcome = read(dir.path(), OUTCOME);
    assert_eq!(outcome["interdiff"], true);
}

#[test]
fn a_generalist_with_no_answer_to_carry_runs_normally_named_and_counted() {
    let dir = two();
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), None);

    let (host, out, err) = review_with(dir.path(), &prior);

    let mut ran = host.agents();
    ran.sort();
    assert_eq!(ran, ["lang-rust", "review-code", "review-spec"], "{err}");
    assert!(out.contains("\ncarried=0\ncarry_fallback=2\n"), "{out}");
    assert!(
        err.contains("review-spec (generalist): runs normally, with no answer of the previous head to carry: the previous review kept no answers of its generalists"),
        "{err}"
    );
    let pack = fs::read_to_string(dir.path().join("review/packs/review-code.md")).unwrap();
    assert!(!pack.contains("Your answer on the previous head"), "{pack}");
    let summary = fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains("2 generalist(s) ran normally"),
        "{summary}"
    );
}

#[test]
fn a_record_of_answers_that_does_not_read_is_named_and_every_generalist_runs_normally() {
    let dir = two();
    let hold = TempDir::new().unwrap();
    let mut prior = previous(hold.path(), None);
    let bad = hold.path().join("bad.json");
    fs::write(&bad, "{").unwrap();
    prior.push(format!("--carry={}", bad.display()));

    let (host, out, err) = review_with(dir.path(), &prior);

    assert_eq!(host.agents().len(), 3, "{err}");
    assert!(out.contains("\ncarried=0\ncarry_fallback=2\n"), "{out}");
    assert!(err.contains("answers do not read"), "{err}");
}

#[test]
fn a_generalist_whose_own_open_finding_is_at_a_changed_file_runs_with_its_answer() {
    let dir = two();
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), Some("none — nothing to add —"));
    // The spec generalist's finding is at a file the pull request no
    // longer changes: no specialist of its is dispatched, yet it is
    // checked again.
    let found = Tracked {
        fid: Fid::new("docs/y.md", vec![], "a gap in the spec"),
        ..spec_finding()
    };
    fs::write(
        hold.path().join("findings.json"),
        serde_json::to_string(&[found]).unwrap(),
    )
    .unwrap();
    let before = format!(
        "{}{}{}",
        section("src/a.rs", "old"),
        section("docs/x.md", "same"),
        section("docs/y.md", "gone")
    );
    fs::write(
        hold.path().join("round.json"),
        serde_json::to_string(&Round::of(BEFORE, &before)).unwrap(),
    )
    .unwrap();

    let (host, out, err) = review_with(dir.path(), &prior);

    assert!(host.agents().contains(&"review-spec".to_owned()), "{err}");
    assert!(out.contains("\ncarried=0\ncarry_fallback=0\n"), "{out}");
    assert!(
        err.contains("review-spec (generalist): runs with no specialist"),
        "{err}"
    );
}

#[test]
fn a_full_round_hands_no_generalist_an_answer_and_keeps_its_answers_for_the_next_review() {
    let dir = two();

    let (host, _, err) = review_with(dir.path(), &[]);

    assert_eq!(host.agents().len(), 4, "{err}");
    let pack = fs::read_to_string(dir.path().join("review/packs/review-code.md")).unwrap();
    assert!(!pack.contains("Your answer on the previous head"), "{pack}");
    let kept = fs::read_to_string(dir.path().join(crate::carry::CARRY)).unwrap();
    let kept: Kept = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept.head, HEAD);
    assert_eq!(kept.answers.len(), 2);
    assert_eq!(kept.dispatch.len(), 2);
}

#[test]
fn a_review_that_did_not_complete_its_agents_keeps_no_answer_to_carry() {
    let dir = two();
    let host = FakeHost::new(fake::either);

    let (code, _, err) = run_with(&host, dir.path(), &["--spent-before", "5"]);

    assert_eq!(code, EXIT_OK, "{err}");
    let kept = fs::read_to_string(dir.path().join(crate::carry::CARRY)).unwrap();
    let kept: Kept = serde_json::from_str(&kept).unwrap();
    assert!(kept.answers.is_empty(), "{kept:?}");
    assert_eq!(kept.dispatch.len(), 2);
}

#[test]
fn an_interdiff_round_that_leaves_nothing_blocking_hands_its_follow_up_full_round_no_answer() {
    let dir = two();
    let hold = TempDir::new().unwrap();
    let mut prior = previous(hold.path(), Some("none — nothing to add —"));
    // Its one finding is on the file that changed, so it is checked and
    // gone: the round leaves nothing blocking and a full round follows.
    let found = Tracked {
        fid: Fid::new("src/a.rs", vec![], "old consequence"),
        agent: "review-code".to_owned(),
        ..spec_finding()
    };
    let path = hold.path().join("findings.json");
    fs::write(&path, serde_json::to_string(&[found]).unwrap()).unwrap();
    prior[0] = format!("--previous={}", path.display());

    let (host, out, err) = review_with(dir.path(), &prior);

    assert!(out.starts_with("verdict=approve\nround=full\n"), "{out}");
    assert!(err.contains("a full round of this head follows"), "{err}");
    assert_eq!(host.agents().len(), 2 + 4, "{err}");
    for name in ["review-code", "review-spec"] {
        let pack = fs::read_to_string(dir.path().join(format!("review/packs/{name}.md"))).unwrap();
        assert!(!pack.contains("Your answer on the previous head"), "{pack}");
    }
    assert!(!dir.path().join("review/previous").exists());
}

#[test]
fn the_carry_flag_goes_with_the_round() {
    let host = FakeHost::new(fake::either);
    let dir = workdir();

    let (code, _, err) = run_with(&host, dir.path(), &["--carry=generalists.json"]);

    assert_eq!(code, EXIT_USAGE, "{err}");
    assert!(err.contains("--carry goes with --round"), "{err}");
}

#[test]
fn an_answer_the_round_cannot_hand_over_fails_the_review_naming_why() {
    let dir = two();
    let hold = TempDir::new().unwrap();
    let prior = previous(hold.path(), Some("none — nothing to add —"));
    // A file where the directory of the answers handed over belongs.
    fs::write(dir.path().join("review/previous"), "not a directory").unwrap();
    let host = FakeHost::new(fake::either);
    let mut extra: Vec<&str> = prior.iter().map(String::as_str).collect();
    extra.push("--breaker-fraction=1");

    let (code, out, _) = run_with(&host, dir.path(), &extra);

    assert_eq!(code, EXIT_FAILURE);
    assert!(out.starts_with("failed="), "{out}");
    assert!(out.contains("remove "), "{out}");
    assert!(host.agents().is_empty());
}
