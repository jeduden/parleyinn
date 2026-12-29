use super::*;

use review_gate::Finding;
use testkit::TempDir;

fn mentions(problems: &[String], text: &str) -> bool {
    problems.iter().any(|p| p.contains(text))
}

fn round(head: &str, files: usize) -> Round {
    Round {
        head: head.to_owned(),
        files: (0..files)
            .map(|i| (format!("f{i}"), "x".to_owned()))
            .collect(),
    }
}

#[test]
fn a_first_review_is_a_full_round_keeping_its_head_and_four_digests() {
    let ok = round(FIRST, 4);
    fn first(out: &str, round: &Round) -> Vec<String> {
        first_problems(&First { out, round })
    }

    assert!(first("round=full\n", &ok).is_empty());
    assert_eq!(first("round=interdiff\n", &ok).len(), 1);
    assert_eq!(first("round=full\n", &round(NEXT, 4)).len(), 1);
    assert_eq!(first("round=full\n", &round(FIRST, 3)).len(), 1);
}

#[test]
fn a_review_cut_off_by_the_cap_keeps_its_head_no_digest_and_counts_the_round() {
    let out = "round=full\nround_unreadable=1\n";

    assert!(capped_problems(out, &round(FIRST, 0)).is_empty());
    assert_eq!(capped_problems(out, &round(FIRST, 4)).len(), 1);
    assert_eq!(capped_problems(out, &round(NEXT, 0)).len(), 1);
    assert_eq!(
        capped_problems("round=full\nround_unreadable=0\n", &round(FIRST, 0)).len(),
        1
    );
}

fn good_outcome() -> ReviewOutcome {
    ReviewOutcome {
        verdict: "request_changes".to_owned(),
        summary: "s".to_owned(),
        findings: vec![Finding {
            path: KEPT.to_owned(),
            line: 3,
            severity: "blocking".to_owned(),
            body: format!("[h] {CARRIED} x"),
        }],
        interdiff: true,
    }
}

fn ran(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn an_interdiff_round_runs_the_changed_file_carries_the_rest_and_requests_changes() {
    let out = "verdict=request_changes\nround=interdiff\n";
    let good = ran(&["lang-rust", "review-code"]);
    fn inter(
        ran: &BTreeSet<String>,
        out: &str,
        outcome: &ReviewOutcome,
        kept: Option<&str>,
    ) -> Vec<String> {
        inter_problems(&Inter {
            ran,
            out,
            outcome,
            kept,
            summary: "\ninterdiff round: 1 file(s) dispatched, 3 not dispatched: \"docs/a.md\"",
        })
    }

    assert!(inter(&good, out, &good_outcome(), Some(NEXT)).is_empty());
    let all = ran(&["lang-rust", "review-code", "lang-markdown"]);
    assert!(mentions(
        &inter(&all, out, &good_outcome(), Some(NEXT)),
        "an interdiff round ran"
    ));
    for bad in [
        "verdict=approve\nround=interdiff\n",
        "verdict=request_changes\nround=full\n",
    ] {
        assert!(mentions(
            &inter(&good, bad, &good_outcome(), Some(NEXT)),
            "does not request changes as one"
        ));
    }
    let plain = ReviewOutcome {
        interdiff: false,
        ..good_outcome()
    };
    assert!(mentions(
        &inter(&good, out, &plain, Some(NEXT)),
        "does not say it is one and carry"
    ));
    let mut bare = good_outcome();
    bare.findings[0].body = format!("{CARRIED} x");
    let mut lost = good_outcome();
    lost.findings.clear();
    for unmarked in [bare, lost] {
        assert!(mentions(
            &inter(&good, out, &unmarked, Some(NEXT)),
            "does not say it is one and carry"
        ));
    }
    assert!(mentions(
        &inter(&good, out, &good_outcome(), None),
        "keeps no round of its own head"
    ));
    let silent = inter_problems(&Inter {
        ran: &good,
        out,
        outcome: &good_outcome(),
        kept: Some(NEXT),
        summary: "full round",
    });
    assert!(mentions(&silent, "in the job summary"), "{silent:?}");
}

/// What a round gave its agents, and the outcome it wrote, that checks
/// the settled finding on the changed file again and carries the other.
fn told() -> Told {
    let context = format!("context\n- `{CHANGED}:3` (blocking): x\n");
    Told {
        out: "round=interdiff\n".to_owned(),
        outcome: ReviewOutcome {
            findings: vec![Finding {
                path: SETTLED.to_owned(),
                line: 3,
                severity: "nit".to_owned(),
                body: format!("[h] settled, rejected by a stakeholder ruling: {CARRIED} x"),
            }],
            ..good_outcome()
        },
        given: BTreeMap::from([("review/context/lang-rust.md".to_owned(), context)]),
    }
}

#[test]
fn a_round_checks_or_carries_a_settled_finding_and_tells_no_agent_of_it() {
    assert!(settled_problems(&told(), &told()).is_empty());

    let full = Told {
        out: "round=full\n".to_owned(),
        ..told()
    };
    let got = settled_problems(&told(), &full);
    assert!(mentions(&got, "is no interdiff round"), "{got:?}");

    let silent = Told {
        given: BTreeMap::from([(
            "review/context/lang-rust.md".to_owned(),
            "context\n".to_owned(),
        )]),
        ..told()
    };
    let got = settled_problems(&silent, &silent);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        mentions(&got, "on a changed file is not checked again"),
        "{got:?}"
    );

    let mut blocking = told();
    blocking.outcome.findings[0].severity = "blocking".to_owned();
    let mut unmarked = told();
    let body = &mut unmarked.outcome.findings[0].body;
    *body = body.replace(CARRIED, "");
    let mut lost = told();
    lost.outcome.findings.clear();
    for bad in [blocking, unmarked, lost] {
        assert_eq!(
            settled_problems(&told(), &bad),
            ["a settled finding on a file that did not change is not carried as a nit"]
        );
    }
}

#[test]
fn a_round_that_gives_an_agent_anything_else_once_a_finding_is_settled_is_named() {
    let mut said = told();
    for text in said.given.values_mut() {
        text.push_str("settled\n");
    }
    let got = settled_problems(&told(), &said);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        mentions(&got, "review/context/lang-rust.md is not what it is with"),
        "{got:?}"
    );

    // One more or one less of them says it too.
    let mut more = told();
    more.given.insert("more".to_owned(), String::new());
    for (open, ruled) in [(told(), more.clone()), (more, told())] {
        let got = settled_problems(&open, &ruled);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(mentions(&got, "more is not what it is with"), "{got:?}");
    }
}

#[test]
fn a_full_round_that_follows_an_interdiff_round_runs_everything_and_reads_whole_diffs() {
    fn follow(runs: usize, out: &str, interdiff: bool, restored: bool) -> Vec<String> {
        followed_problems(&Followed {
            runs,
            out,
            interdiff,
            restored,
        })
    }
    let out = "verdict=approve\nround=full\n";

    assert!(follow(7, out, false, true).is_empty());
    assert!(mentions(
        &follow(2, out, false, true),
        "is not followed by a full round"
    ));
    assert!(mentions(
        &follow(7, "verdict=approve\nround=interdiff\n", false, true),
        "is not followed"
    ));
    assert!(mentions(
        &follow(7, "verdict=request_changes\nround=full\n", false, true),
        "is not followed"
    ));
    assert!(mentions(
        &follow(7, out, true, true),
        "says it is an interdiff round"
    ));
    assert!(mentions(&follow(7, out, false, false), "narrowed"));
}

#[test]
fn a_full_round_counts_its_unreadable_records() {
    let out = "round=full\nround_unreadable=1\n";

    assert!(full_problems("c", (ALL, out), "1").is_empty());
    assert_eq!(full_problems("c", (ALL, out), "0").len(), 1);
    assert_eq!(full_problems("c", (2, out), "1").len(), 1);
    // The full round's own output hides an interdiff round before it.
    let twice = full_problems("c", (SOME + ALL, out), "1");
    assert!(mentions(&twice, "and no other (7 runs)"), "{twice:?}");
    assert_eq!(
        full_problems("c", (ALL, "round=interdiff\nround_unreadable=1\n"), "1").len(),
        1
    );
    assert_eq!(full_problems("c", (ALL, "round=full\n"), "1").len(), 1);
}

#[test]
fn a_directory_that_cannot_be_written_or_a_review_that_cannot_run_is_an_error() {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("file"), "x").unwrap();

    assert!(
        put(&dir.path().join("file/under"), "t")
            .unwrap_err()
            .starts_with("write ")
    );
    let bad = run(&ControlHost::default(), dir.path(), &["--bogus".to_owned()]).unwrap_err();
    assert!(bad.starts_with("review-run exited 2"), "{bad}");
}

#[test]
fn a_file_the_review_wrote_and_cannot_be_read_is_an_error_naming_it() {
    let dir = TempDir::new().unwrap();
    put(&dir.path().join("a.txt"), "text").unwrap();

    assert_eq!(read(dir.path().join("a.txt")), Ok("text".to_owned()));
    let err = read(dir.path().join("none.json")).unwrap_err();
    assert!(err.starts_with("read "), "{err}");
    assert!(err.contains("none.json: "), "{err}");
}

#[test]
fn what_a_round_gave_its_agents_is_read_by_path_or_named_when_it_does_not_read() {
    let dir = TempDir::new().unwrap();
    let nothing = given_in(dir.path()).unwrap_err();
    assert_eq!(
        nothing,
        "list review/diffs: No such file or directory (os error 2)"
    );

    for rel in GIVEN {
        put(&dir.path().join(rel).join("a.md"), rel).unwrap();
    }
    let want = GIVEN.map(|rel| (format!("{rel}/a.md"), rel.to_owned()));
    assert_eq!(given_in(dir.path()), Ok(BTreeMap::from(want)));

    let unread = dir.path().join("review/packs/dir");
    fs::create_dir(&unread).unwrap();
    assert_eq!(
        given_in(dir.path()).unwrap_err(),
        format!("read {}: Is a directory (os error 21)", unread.display())
    );
}

#[test]
fn a_settled_round_that_cannot_be_laid_out_or_ruled_on_is_an_error_saying_why() {
    let dir = TempDir::new().unwrap();
    let record = dir.path().join("round.json");
    put(&record, "{").unwrap();
    let round = |checkout: &Checkout| settled_round(checkout, dir.path(), &record).unwrap_err();

    let no_agents = round(&Checkout::new(dir.path()));
    assert!(no_agents.starts_with("read .claude/agents/"), "{no_agents}");
    let checkout = Checkout::new(&testkit::repo_root());
    let rulings = dir.path().join("rulings.json");
    fs::create_dir(&rulings).unwrap();
    assert_eq!(
        round(&checkout),
        format!("write {}: Is a directory (os error 21)", rulings.display())
    );
    fs::remove_dir(&rulings).unwrap();
    fs::write(dir.path().join("ruled"), "a file").unwrap();
    let ruled = round(&checkout);
    assert!(ruled.starts_with("make "), "{ruled}");
}

#[test]
fn the_flags_say_the_previous_findings_the_round_and_whether_its_head_is_an_ancestor() {
    let got = flags(Path::new("f.json"), Path::new("r.json"), false);

    assert_eq!(got[2..4], ["--previous", "f.json"]);
    assert_eq!(got[4..], ["--round", "r.json", "--round-ancestor", "no"]);
    assert_eq!(flags(Path::new("f"), Path::new("r"), true)[7], "yes");
}

#[test]
fn a_dropped_file_s_open_finding_must_be_carried_and_its_path_named_in_the_summary() {
    fn dropped(out: &str, outcome: &ReviewOutcome, summary: &str) -> Vec<String> {
        dropped_problems(&Dropped {
            out,
            outcome,
            summary,
        })
    }
    let out = "verdict=request_changes\nround=interdiff\n";
    let said = "interdiff round: 0 file(s) dispatched, 4 not dispatched: \"tests/a.rs\"";
    let outcome = ReviewOutcome {
        interdiff: true,
        findings: vec![review_gate::Finding {
            path: DROPPED.to_owned(),
            line: 3,
            severity: review_gate::BLOCKING.to_owned(),
            body: format!("[h] {CARRIED} x"),
        }],
        ..ReviewOutcome::default()
    };

    assert!(dropped(out, &outcome, said).is_empty());
    let mut bare = outcome.clone();
    bare.findings[0].body = format!("{CARRIED} x");
    let mut lost = outcome.clone();
    lost.findings.clear();
    for unmarked in [bare, lost] {
        assert!(mentions(
            &dropped(out, &unmarked, said),
            "loses the open finding"
        ));
    }
    assert!(mentions(
        &dropped("verdict=approve\nround=interdiff\n", &outcome, said),
        "loses the open finding"
    ));
    assert!(mentions(
        &dropped(out, &outcome, "interdiff round"),
        "in the job summary"
    ));
}
