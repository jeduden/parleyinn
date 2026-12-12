use super::*;

use review_gate::Finding;
use review_run::carry::Answer;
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

/// The answers a review of `head` kept, of the generalists named, each
/// weighed at `head`.
fn kept_of(head: &str, generalists: &[(&str, &str)]) -> Kept {
    Kept {
        head: head.to_owned(),
        dispatch: [
            ("review-code", "lang-rust"),
            ("review-spec", "lang-markdown"),
        ]
        .map(|(g, s)| (g.to_owned(), ran(&[s])))
        .into(),
        answers: generalists
            .iter()
            .map(|(g, at)| {
                (
                    (*g).to_owned(),
                    Answer {
                        head: (*at).to_owned(),
                        answer: "none — nothing to add — x".to_owned(),
                    },
                )
            })
            .into_iter()
            .collect(),
    }
}

fn both(head: &str) -> Kept {
    kept_of(head, &[("review-code", head), ("review-spec", head)])
}

#[test]
fn a_first_review_is_a_full_round_keeping_its_head_four_digests_and_its_generalists_answers() {
    let ok = round(FIRST, 4);
    fn first(out: &str, round: &Round, kept: &Kept) -> Vec<String> {
        first_problems(&First { out, round, kept })
    }
    let kept = both(FIRST);

    assert!(first("round=full\n", &ok, &kept).is_empty());
    assert_eq!(first("round=interdiff\n", &ok, &kept).len(), 1);
    assert_eq!(first("round=full\n", &round(NEXT, 4), &kept).len(), 1);
    assert_eq!(first("round=full\n", &round(FIRST, 3), &kept).len(), 1);
    assert_eq!(first("round=full\n", &ok, &both(NEXT)).len(), 1);
    let one = kept_of(FIRST, &[("review-code", FIRST)]);
    assert_eq!(first("round=full\n", &ok, &one).len(), 1);
    let mut undispatched = both(FIRST);
    undispatched.dispatch.clear();
    assert_eq!(first("round=full\n", &ok, &undispatched).len(), 1);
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
            body: format!("{CARRIED} x"),
        }],
        interdiff: true,
    }
}

fn ran(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

const OUT: &str = "verdict=request_changes\nround=interdiff\ncarried=1\ncarry_fallback=0\n";

/// What an interdiff round that carried a generalist wrote besides its
/// outcome.
struct Extras {
    summary: String,
    consulted: BTreeSet<String>,
    pack: String,
    kept: Kept,
}

impl Extras {
    fn good() -> Self {
        Self {
            summary: format!(
                "\ninterdiff round: 1 file(s) dispatched, 3 not dispatched: \"docs/a.md\"\n\
                 1 generalist(s) not run, their answer carried: review-spec (carried from {FIRST})."
            ),
            consulted: ran(&["lang-rust", "review-code"]),
            pack: format!("## Your answer on the previous head {FIRST}\n"),
            kept: kept_of(NEXT, &[("review-spec", FIRST), ("review-code", NEXT)]),
        }
    }
}

fn inter_with(
    ran: &BTreeSet<String>,
    out: &str,
    outcome: &ReviewOutcome,
    kept: Option<&str>,
    extras: &Extras,
) -> Vec<String> {
    inter_problems(&Inter {
        ran,
        out,
        outcome,
        kept,
        summary: &extras.summary,
        consulted: &extras.consulted,
        pack: &extras.pack,
        kept_answers: &extras.kept,
    })
}

#[test]
fn an_interdiff_round_runs_the_changed_file_carries_the_rest_and_requests_changes() {
    let out = OUT;
    let good = ran(&["lang-rust", "review-code"]);
    fn inter(
        ran: &BTreeSet<String>,
        out: &str,
        outcome: &ReviewOutcome,
        kept: Option<&str>,
    ) -> Vec<String> {
        inter_with(ran, out, outcome, kept, &Extras::good())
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
    let unmarked = ReviewOutcome {
        findings: vec![],
        ..good_outcome()
    };
    assert!(mentions(
        &inter(&good, out, &unmarked, Some(NEXT)),
        "does not say it is one and carry"
    ));
    assert!(mentions(
        &inter(&good, out, &good_outcome(), None),
        "keeps no round of its own head"
    ));
    let silent = Extras {
        summary: "full round".to_owned(),
        ..Extras::good()
    };
    let got = inter_with(&good, out, &good_outcome(), Some(NEXT), &silent);
    assert!(mentions(&got, "in the job summary"), "{got:?}");
}

#[test]
fn an_interdiff_round_that_does_not_carry_or_count_or_hand_over_a_generalist_s_answer_is_named() {
    let good = ran(&["lang-rust", "review-code"]);
    let check =
        |out: &str, extras: &Extras| inter_with(&good, out, &good_outcome(), Some(NEXT), extras);

    for out in [
        "verdict=request_changes\nround=interdiff\ncarried=0\ncarry_fallback=0\n",
        "verdict=request_changes\nround=interdiff\ncarried=1\ncarry_fallback=1\n",
        "verdict=request_changes\nround=interdiff\n",
    ] {
        let got = check(out, &Extras::good());
        assert!(
            mentions(&got, "does not count the generalist it carried"),
            "{got:?}"
        );
    }
    let unnamed = Extras {
        summary: "interdiff round: 1 file(s) dispatched \"docs/a.md\"".to_owned(),
        ..Extras::good()
    };
    assert!(mentions(
        &check(OUT, &unnamed),
        "which generalist it carried"
    ));
    let counted = Extras {
        consulted: ran(&["lang-rust", "review-code", "review-spec"]),
        ..Extras::good()
    };
    assert!(mentions(
        &check(OUT, &counted),
        "among the agents it consulted"
    ));
    let bare = Extras {
        pack: "## Reports\n".to_owned(),
        ..Extras::good()
    };
    assert!(mentions(&check(OUT, &bare), "weighing pack"));
    for kept in [
        kept_of(NEXT, &[("review-spec", NEXT), ("review-code", NEXT)]),
        kept_of(NEXT, &[("review-spec", FIRST), ("review-code", FIRST)]),
        kept_of(NEXT, &[]),
    ] {
        let extras = Extras {
            kept,
            ..Extras::good()
        };
        assert!(mentions(&check(OUT, &extras), "keep the carried answer"));
    }
}

#[test]
fn an_interdiff_round_with_no_answer_to_carry_runs_every_generalist_normally_counted() {
    let all = ran(&["lang-rust", "review-code", "review-spec"]);
    let out = "verdict=request_changes\nround=interdiff\ncarried=0\ncarry_fallback=2\n";
    fn check(ran: &BTreeSet<String>, out: &str, outcome: &ReviewOutcome) -> Vec<String> {
        fallback_problems(&Fallback { ran, out, outcome })
    }

    assert!(check(&all, out, &good_outcome()).is_empty());
    let carried = ran(&["lang-rust", "review-code"]);
    assert_eq!(check(&carried, out, &good_outcome()).len(), 1);
    let uncounted = "verdict=request_changes\nround=interdiff\ncarried=0\ncarry_fallback=0\n";
    assert_eq!(check(&all, uncounted, &good_outcome()).len(), 1);
    assert_eq!(
        check(
            &all,
            "verdict=approve\ncarried=0\ncarry_fallback=2\n",
            &good_outcome()
        )
        .len(),
        1
    );
    let plain = ReviewOutcome {
        interdiff: false,
        ..good_outcome()
    };
    assert_eq!(check(&all, out, &plain).len(), 1);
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
fn the_flags_say_the_previous_findings_the_round_and_whether_its_head_is_an_ancestor() {
    let got = flags(Path::new("f.json"), Path::new("r.json"), false, None);

    assert_eq!(got[2..4], ["--previous", "f.json"]);
    assert_eq!(got[4..], ["--round", "r.json", "--round-ancestor", "no"]);
    assert_eq!(flags(Path::new("f"), Path::new("r"), true, None)[7], "yes");
    let carried = flags(
        Path::new("f"),
        Path::new("r"),
        true,
        Some(Path::new("g.json")),
    );
    assert_eq!(carried[8..], ["--carry", "g.json"]);
}

#[test]
fn a_dropped_file_s_open_finding_must_be_carried_and_its_path_named_in_the_summary() {
    fn dropped(out: &str, outcome: &ReviewOutcome, summary: &str) -> Vec<String> {
        dropped_with(&BTreeSet::new(), out, outcome, summary)
    }
    fn dropped_with(
        ran: &BTreeSet<String>,
        out: &str,
        outcome: &ReviewOutcome,
        summary: &str,
    ) -> Vec<String> {
        dropped_problems(&Dropped {
            ran,
            out,
            outcome,
            summary,
        })
    }
    let out = "verdict=request_changes\nround=interdiff\ncarried=2\n";
    let said = "interdiff round: 0 file(s) dispatched, 4 not dispatched: \"tests/a.rs\"";
    let outcome = ReviewOutcome {
        interdiff: true,
        findings: vec![review_gate::Finding {
            path: DROPPED.to_owned(),
            line: 3,
            severity: review_gate::BLOCKING.to_owned(),
            body: format!("{CARRIED} x"),
        }],
        ..ReviewOutcome::default()
    };

    assert!(dropped(out, &outcome, said).is_empty());
    let lost = ReviewOutcome {
        findings: vec![],
        ..outcome.clone()
    };
    assert!(mentions(
        &dropped(out, &lost, said),
        "loses the open finding"
    ));
    assert!(mentions(
        &dropped("verdict=approve\nround=interdiff\n", &outcome, said),
        "loses the open finding"
    ));
    assert!(mentions(
        &dropped(out, &outcome, "interdiff round"),
        "in the job summary"
    ));
    let every = ran(&["review-code"]);
    assert!(mentions(
        &dropped_with(&every, out, &outcome, said),
        "both generalists are carried, none run"
    ));
    let one = "verdict=request_changes\nround=interdiff\ncarried=1\n";
    assert!(mentions(
        &dropped(one, &outcome, said),
        "both generalists are carried, none run"
    ));
}

#[test]
fn a_generalist_with_its_own_open_finding_at_a_changed_file_runs_with_its_answer() {
    let all = ran(&["lang-rust", "review-code", "review-spec"]);
    let out = "verdict=request_changes\ncarried=0\ncarry_fallback=0\n";
    let pack = format!("## Your answer on the previous head {FIRST}\n");
    fn check(ran: &BTreeSet<String>, out: &str, pack: &str) -> Vec<String> {
        rerun_problems(&Rerun { ran, out, pack })
    }

    assert!(check(&all, out, &pack).is_empty());
    let carried = ran(&["lang-rust", "review-code"]);
    assert!(mentions(&check(&carried, out, &pack), "is not run again"));
    let counted = "verdict=request_changes\ncarried=1\ncarry_fallback=0\n";
    assert!(mentions(&check(&all, counted, &pack), "is not run again"));
    let fell = "verdict=request_changes\ncarried=0\ncarry_fallback=1\n";
    assert!(mentions(&check(&all, fell, &pack), "is not run again"));
    assert!(mentions(
        &check(&all, out, "## Reports\n"),
        "not handed its answer"
    ));
}
