use super::*;

use testkit::TempDir;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

/// A review job's steps as the loader writes them, scripts inline: the
/// text each need of `workflow_problems` reads, and nothing of the repo.
const JOB_TEXT: &str = r#"      - name: Fetch the previous findings
        run: |
          review-run previous select --of findings
          git merge-base --is-ancestor "$OLD" "$HEAD_SHA"
          echo "round.json fetched"
          echo "generalists.json fetched"
          echo "round_args=$round_args --carry=g"
          echo "round_args=--round=r --round-ancestor=yes" >> "$GITHUB_OUTPUT"
      - name: Review
        env:
          ROUND_ARGS: ${{ steps.previous.outputs.round_args }}
        run: cargo run -p review-run -- --workdir w $ROUND_ARGS # outputs.round_args
      - name: Scrub
        run: cargo run -p review-eval -- scrub --path review/round.json --path review/generalists.json
      - name: Keep the tracked findings
        uses: actions/upload-artifact@x
        with:
          name: review-findings-pr-${{ steps.pull_head.outputs.number }}
          path: |
            review/findings.json
            review/round.json
            review/generalists.json
"#;

fn job() -> String {
    JOB_TEXT.to_owned()
}

/// The review job with `from` replaced by `to`, which must be there.
fn mutated(from: &str, to: &str) -> String {
    let text = job();
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1)
}

fn mentions(problems: &[String], text: &str) -> bool {
    problems.iter().any(|p| p.contains(text))
}

#[test]
fn the_checkout_s_review_reads_only_what_changed_after_its_first_round() {
    let work = TempDir::new().unwrap();

    assert_eq!(interdiff_problems(&repo(), work.path()), Ok(Vec::new()));
}

const SCRUB: &str = "scripts/review-scrub.sh";
const PREVIOUS: &str = "scripts/review-previous.sh";

/// A checkout in `dir` whose review job runs its fetch and its scrub as
/// scripts, each its own file copied from the repository, and keeps the
/// agent definitions the rounds read.
fn script_checkout(dir: &std::path::Path) -> Checkout {
    let real = repo();
    let put = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let checkout = "      - uses: actions/checkout@x\n";
    let workflow = format!(
        "jobs:\n  review:\n    steps:\n{checkout}      - name: Fetch\n        run: {PREVIOUS}\n\
         {REVIEW_STEP}      - name: Scrub\n        run: {SCRUB}\n{UPLOAD_STEP}"
    );
    put(WORKFLOW, &workflow);
    for file in [PREVIOUS, SCRUB] {
        put(file, &real.read(file).unwrap());
    }
    for name in std::fs::read_dir(testkit::repo_root().join(".claude/agents")).unwrap() {
        let name = name.unwrap().file_name().into_string().unwrap();
        let file = format!(".claude/agents/{name}");
        put(&file, &real.read(&file).unwrap());
    }

    Checkout::new(dir)
}

const REVIEW_STEP: &str = "      - name: Review\n        env:\n          ROUND_ARGS: \
    ${{ steps.previous.outputs.round_args }}\n        run: cargo run -p review-run -- --workdir w \
    $ROUND_ARGS # outputs.round_args\n";
const UPLOAD_STEP: &str = "      - uses: actions/upload-artifact@x\n        with:\n          \
    name: review-findings-pr-${{ steps.pull_head.outputs.number }}\n          path: |\n            \
    review/round.json\n            review/generalists.json\n";

#[test]
fn the_needles_are_found_through_the_scripts_the_job_runs() {
    let dir = TempDir::new().unwrap();
    let work = TempDir::new().unwrap();
    let checkout = script_checkout(dir.path());

    assert_eq!(interdiff_problems(&checkout, work.path()), Ok(Vec::new()));

    let scrub = std::fs::read_to_string(dir.path().join(SCRUB)).unwrap();
    let cut = scrub.replacen(" --path review/round.json", "", 1);
    assert_ne!(cut, scrub);
    std::fs::write(dir.path().join(SCRUB), cut).unwrap();
    let got = interdiff_problems(&checkout, work.path()).unwrap();
    assert!(
        mentions(&got, "the round record is not scrubbed"),
        "{got:?}"
    );
}

#[test]
fn a_workflow_without_the_review_job_or_that_cannot_be_read_is_an_error() {
    let dir = TempDir::new().unwrap();
    let work = TempDir::new().unwrap();
    assert!(interdiff_problems(&Checkout::new(dir.path()), work.path()).is_err());
    let flow = dir.path().join(WORKFLOW);
    std::fs::create_dir_all(flow.parent().unwrap()).unwrap();
    std::fs::write(&flow, "jobs:\n  other:\n    steps:\n      - run: x\n").unwrap();

    let got = interdiff_problems(&Checkout::new(dir.path()), work.path());

    assert_eq!(got, Ok(vec![format!("{WORKFLOW} has no job {JOB}")]));
}

#[test]
fn a_fetch_that_keeps_no_round_or_asks_git_nothing_is_named() {
    for (from, to, want) in [
        ("round.json", "other.json", "fetches no round record"),
        (
            "merge-base --is-ancestor",
            "merge-base --other",
            "whether the previous head is an ancestor",
        ),
        ("round_args=", "other=", "no flags for the round record"),
        (
            "--round-ancestor",
            "--other",
            "of whether the previous head",
        ),
    ] {
        let got = workflow_problems(&job().replace(from, to));

        assert!(mentions(&got, want), "{from}: {got:?}");
    }
}

#[test]
fn a_review_run_not_given_the_round_or_a_round_left_unscrubbed_or_unkept_is_named() {
    let got = workflow_problems(&mutated("$ROUND_ARGS", "$OTHER"));
    assert!(mentions(&got, "not given the previous round"), "{got:?}");

    let got = workflow_problems(&mutated("--path review/round.json", "--path review/x.json"));
    assert!(mentions(&got, "round record is not scrubbed"), "{got:?}");

    let got = workflow_problems(&mutated("            review/round.json\n", ""));
    assert!(mentions(&got, "keeps no review/round.json"), "{got:?}");
}

#[test]
fn the_job_fixture_is_clean() {
    assert_eq!(workflow_problems(&job()), Vec::<String>::new());
}

#[test]
fn a_job_with_none_of_it_names_every_part() {
    let got = workflow_problems("      - run: x\n");

    assert_eq!(got.len(), 11, "{got:?}");
}

#[test]
fn the_decision_holds() {
    assert_eq!(decision_problems(), Vec::<String>::new());
}

#[test]
fn the_gate_names_an_approval_from_an_interdiff_round_malformed() {
    assert_eq!(gate_problems(), Vec::<String>::new());
}

#[test]
fn a_work_directory_the_rounds_cannot_be_laid_in_is_named() {
    let dir = TempDir::new().unwrap();

    let got = round_problems(&Checkout::new(dir.path()), dir.path());

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].starts_with("the rounds of a pull request reviewed twice: "),
        "{got:?}"
    );
}

fn rules<'a>(
    decide: Decide<'a>,
    follows: &'a dyn Fn(&Mode, usize) -> bool,
    approves: &'a dyn Fn(&Mode) -> bool,
) -> Rules<'a> {
    Rules {
        digests: &digests,
        decide,
        follows,
        approves,
    }
}

fn changed_all(now: &Digests) -> Mode {
    Mode::Interdiff(review_run::interdiff::Interdiff {
        dispatch: now.keys().cloned().collect(),
        carried: BTreeSet::new(),
    })
}

#[test]
fn a_decision_that_is_always_full_or_always_interdiff_is_named() {
    let full = |_: Option<&Round>, _: &[Tracked], _: bool, _: &Digests| Mode::Full(Why::NoPrevious);
    let always = |_: Option<&Round>, _: &[Tracked], _: bool, now: &Digests| changed_all(now);

    let got = decision_problems_with(&rules(&full, &follows_full, &may_approve));
    assert!(
        mentions(
            &got,
            "an open blocking finding and an ancestor is a full round"
        ),
        "{got:?}"
    );
    assert!(mentions(&got, "dispatches"), "{got:?}");
    assert!(mentions(&got, "not carried"), "{got:?}");

    let got = decision_problems_with(&rules(&always, &follows_full, &may_approve));
    for case in [
        "no previous round",
        "a head that is no ancestor",
        "no open blocking finding",
        "a merge of main that changed no file",
    ] {
        assert!(
            mentions(&got, &format!("{case} is a interdiff round")),
            "{case}: {got:?}"
        );
    }
    assert!(mentions(&got, "not carried"), "{got:?}");
}

#[test]
fn a_follow_rule_or_approval_rule_that_is_wrong_is_named() {
    let real = |round: Option<&Round>, f: &[Tracked], a: bool, n: &Digests| decide(round, f, a, n);

    let got = decision_problems_with(&rules(&real, &|_, _| false, &may_approve));
    assert!(mentions(&got, "is not followed by a full round"), "{got:?}");

    let got = decision_problems_with(&rules(&real, &|_, _| true, &|_| true));
    assert!(mentions(&got, "a full round follows a round"), "{got:?}");
    assert!(
        mentions(&got, "may approve from an interdiff round"),
        "{got:?}"
    );
}

#[test]
fn a_gate_that_parses_or_decides_an_interdiff_approval_is_named() {
    let lenient = review_gate::parse_outcome;
    let strict_free = |_: &str| Ok(ReviewOutcome::default());
    let none = |_: &Input| Ok(None);

    let got = gate_problems_with(&Gate {
        parse: &strict_free,
        decide: &none,
    });
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(mentions(&got, "does not name an approval"), "{got:?}");
    assert!(mentions(&got, "decides an approval"), "{got:?}");
    let got = gate_problems_with(&Gate {
        parse: &lenient,
        decide: &review_gate::decide,
    });
    assert!(got.is_empty());
}

#[test]
fn a_digest_that_follows_the_hunk_places_or_ignores_a_changed_line_is_named() {
    let real = |round: Option<&Round>, f: &[Tracked], a: bool, n: &Digests| decide(round, f, a, n);
    let whole = |diff: &str| -> Digests {
        review_bundle::diff::file_changes(diff)
            .into_keys()
            .map(|p| (p, diff.to_owned()))
            .collect()
    };
    let none = |_: &str| -> Digests {
        [
            ("a.rs".to_owned(), "x".to_owned()),
            ("b.rs".to_owned(), "x".to_owned()),
        ]
        .into()
    };

    let by_text = decision_problems_with(&Rules {
        digests: &whole,
        decide: &real,
        follows: &follows_full,
        approves: &may_approve,
    });
    let blind = decision_problems_with(&Rules {
        digests: &none,
        decide: &real,
        follows: &follows_full,
        approves: &may_approve,
    });

    assert!(
        mentions(&by_text, "a digest changes with a merge of main"),
        "{by_text:?}"
    );
    assert!(
        mentions(&blind, "a digest changes with a merge of main"),
        "{blind:?}"
    );
}

#[test]
fn a_digest_rule_that_reads_no_file_is_named_without_a_panic() {
    let real = |round: Option<&Round>, f: &[Tracked], a: bool, n: &Digests| decide(round, f, a, n);
    let none = |_: &str| Digests::new();
    let mut r = rules(&real, &follows_full, &may_approve);
    r.digests = &none;

    let got = decision_problems_with(&r);

    assert!(mentions(&got, "a digest changes with a merge"), "{got:?}");
    assert!(mentions(&got, "kept no digest of b.rs"), "{got:?}");
}
