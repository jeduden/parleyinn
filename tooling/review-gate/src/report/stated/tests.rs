use super::*;
use crate::report::{assemble, report_check};

const FIVE: [&str; 5] = [
    "a.rs:1 — if not addressed: a hook panics — ENG-04",
    "b.rs:2 — if not addressed: a pin is lost — I3",
    "c.rs:3 — request: add a cap — reports grow",
    "d.rs:4 — if not addressed: a socket opens — I4, ENG-16",
    "e.rs:5 — if not addressed: a drop goes uncounted — I6",
];

/// A report of five findings, a line saying all is well, a withdrawal
/// at a placeholder and a finding line in no form at a place.
fn mixed() -> String {
    format!(
        "{}\n{}\nf.rs:6 — if not addressed: the range matches — no finding.\n{}\n\
         withdrawn: docs/srs/… — a placeholder\n{}\na.rs:9 — nit — x\n{}\n\
         outcome: findings — five.\n",
        FIVE[0], FIVE[1], FIVE[2], FIVE[3], FIVE[4]
    )
}

#[test]
fn a_split_keeps_the_findings_sets_aside_what_is_no_finding_and_keeps_a_line_in_no_form() {
    let got = split(&mixed());

    assert_eq!(
        got.clean,
        format!(
            "{}\n{}\n{}\n{}\na.rs:9 — in no form: a.rs:9 — nit — x\n{}\noutcome: findings — five.\n",
            FIVE[0], FIVE[1], FIVE[2], FIVE[3], FIVE[4]
        )
    );
    assert_eq!(
        got.ignored,
        [
            Ignored {
                line: 3,
                text: "f.rs:6 — if not addressed: the range matches — no finding.".to_owned(),
                reason: Reason::AllWell,
            },
            Ignored {
                line: 5,
                text: "withdrawn: docs/srs/… — a placeholder".to_owned(),
                reason: Reason::Placeholder,
            },
            Ignored {
                line: 7,
                text: "a.rs:9 — nit — x".to_owned(),
                reason: Reason::NoForm,
            },
        ]
    );
    assert!(got.unreadable.is_empty());
    assert_eq!(
        report_check(Some(&got.clean), Some("outcome: findings — five."), None),
        None
    );
}

#[test]
fn the_lines_of_run_1428_are_set_aside_not_refused() {
    // lang-rust says at its place that it found nothing, then why: the
    // first words after the dash are `no finding`, so it says all is well.
    let soak = "crates/store/tests/soak.rs:1 — no finding; the soak's unwrap calls sit in an integration test…";
    // A withdrawal whose place is `docs/srs/…` names no file and line:
    // the agent says itself it is a placeholder.
    let placeholder =
        "withdrawn: docs/srs/… — a placeholder left in my first message, not a finding";
    let report = format!("{soak}\n{placeholder}\noutcome: none — nothing.");

    let got = split(&report);

    assert_eq!(got.clean, "outcome: none — nothing.\n");
    assert_eq!(
        got.ignored
            .iter()
            .map(|i| (i.line, i.reason))
            .collect::<Vec<_>>(),
        [(1, Reason::AllWell), (2, Reason::Placeholder)]
    );
    assert!(got.unreadable.is_empty());
}

#[test]
fn a_split_sets_aside_the_notes_the_assembly_writes() {
    let report = assemble(
        &[
            "a.rs:1 — if not addressed: x — I2".to_owned(),
            "withdrawn: b.rs:2 — it holds".to_owned(),
            "c.rs:3 — fine".to_owned(),
            "d.rs:4 — if not addressed: y, breaking I3.".to_owned(),
        ],
        "outcome: findings — x",
        None,
    );

    let got = split(&report);

    assert_eq!(
        got.clean,
        "a.rs:1 — if not addressed: x — I2\n\
         d.rs:4 — if not addressed: y, breaking I3. — I3\n\
         outcome: findings — x\n"
    );
    assert_eq!(
        got.ignored
            .iter()
            .map(|i| (i.line, i.reason))
            .collect::<Vec<_>>(),
        [
            (2, Reason::WithdrewNothing),
            (3, Reason::AllWell),
            (5, Reason::OffForm)
        ]
    );
    assert_eq!(
        got.ignored[2].text,
        "note: read off its form: d.rs:4 — if not addressed: y, breaking I3."
    );
    assert!(got.unreadable.is_empty());
}

#[test]
fn a_split_keeps_a_revision_that_found_nothing_as_the_finding_it_states() {
    let report = assemble(
        &["revised: c.rs:1 — if not addressed: x — I2".to_owned()],
        "outcome: findings — x",
        None,
    );

    let got = split(&report);

    assert_eq!(
        got.clean,
        "c.rs:1 — if not addressed: x — I2\noutcome: findings — x\n"
    );
    assert!(got.ignored.is_empty() && got.unreadable.is_empty());
    let left = split("revised: c.rs:1 — if not addressed: x — I2\noutcome: findings — x");
    assert_eq!(
        derived_outcome(&left.clean),
        "outcome: findings — 1 finding stated in the run log"
    );
}

#[test]
fn a_split_keeps_each_line_that_does_not_read_at_the_place_it_names() {
    let report = "I read it.\n\
                  a.rs:1 if not addressed: x — I2\n\
                  a.rs:2 — if not addressed: x\n\
                  a.rs:3 — the range matches\n\
                  `path:line` — if not addressed: x — I2\n\
                  revised: a.rs:4 — nit — x\n\
                  withdrawn: a.rs — no line\n\
                  finding: a.rs:5 — if not addressed: x\n\
                  outcome: none — x";

    let got = split(report);

    assert_eq!(
        got.clean,
        "I read it.\n\
         a.rs:1 — in no form: a.rs:1 if not addressed: x — I2\n\
         a.rs:2 — in no form: a.rs:2 — if not addressed: x\n\
         a.rs:3 — in no form: a.rs:3 — the range matches\n\
         a.rs:4 — in no form: revised: a.rs:4 — nit — x\n\
         a.rs:5 — in no form: finding: a.rs:5 — if not addressed: x\n\
         outcome: none — x\n"
    );
    assert_eq!(
        got.ignored
            .iter()
            .map(|i| (i.line, i.reason))
            .collect::<Vec<_>>(),
        [2, 3, 4, 6, 8].map(|line| (line, Reason::NoForm))
    );
    assert_eq!(stated_check(&got.clean, None), None);
}

#[test]
fn a_split_names_each_line_that_does_not_read_at_no_place_with_the_gate_s_problem() {
    let report = "`path:line` — if not addressed: x — I2\n\
                  withdrawn: a.rs — no line\n\
                  — if not addressed: x — I2\n\
                  outcome: none — x";

    let got = split(report);

    assert_eq!(got.clean, "outcome: none — x\n");
    assert!(got.ignored.is_empty());
    assert_eq!(
        got.unreadable
            .iter()
            .map(|u| (u.line, u.problem.clone()))
            .collect::<Vec<_>>(),
        [
            (1, Problem::TemplatePlace { line: 1 }),
            (2, Problem::Malformed { line: 2 }),
            (3, Problem::Malformed { line: 3 }),
        ]
    );
}

#[test]
fn a_line_its_specialist_wrote_in_no_form_is_kept_in_no_form_listed_and_counted() {
    let own = "a.rs:1 — in no form: a.rs:1 — if not addressed: it panics — ENG-999";
    let report = format!("{}\n{own}\noutcome: findings — one.\n", FIVE[1]);

    let split = split(&report);

    assert_eq!(
        split.clean,
        format!(
            "{}\n{}\noutcome: findings — one.\n",
            FIVE[1],
            no_form("a.rs", 1, own)
        )
    );
    assert_eq!(
        split.ignored,
        [Ignored {
            line: 2,
            text: own.to_owned(),
            reason: Reason::NoForm,
        }]
    );
    assert!(split.unreadable.is_empty());
}

#[test]
fn a_split_with_the_known_ids_keeps_a_finding_citing_an_unknown_one_in_no_form() {
    let report = "a.rs:1 — if not addressed: x — ENG-04\n\
                  b.rs:2 — if not addressed: y — PIN-99\n\
                  revised: c.rs:3 — if not addressed: z — ENG-98\n\
                  d.rs:4 — request: add a cap — why\n\
                  outcome: findings — x";
    let known = ["ENG-04".to_owned()].into_iter().collect();

    let got = split_with(report, Some(&known));

    assert_eq!(
        got.clean,
        "a.rs:1 — if not addressed: x — ENG-04\n\
         b.rs:2 — in no form: b.rs:2 — if not addressed: y — PIN-99\n\
         c.rs:3 — in no form: revised: c.rs:3 — if not addressed: z — ENG-98\n\
         d.rs:4 — request: add a cap — why\noutcome: findings — x\n"
    );
    assert_eq!(
        got.ignored
            .iter()
            .map(|i| (i.line, i.reason))
            .collect::<Vec<_>>(),
        [(2, Reason::NoForm), (3, Reason::NoForm)]
    );
    assert!(got.unreadable.is_empty());
    assert!(split(report).ignored.is_empty());
}

#[test]
fn says_all_well_reads_all_is_well_first_or_last_after_a_place() {
    for text in [
        "a.rs:1 — fine",
        "a.rs:1 — No findings: the row holds",
        "a.rs:1 — none. The row holds — as read",
        "a.rs:1 — if not addressed: x — sound",
        "**a.rs:1** — no finding",
        "a.rs:1 — fine.",
        "a.rs:1 — sound!",
        // Run 1428's: `unwrap` and the test it sits in are no defect.
        "crates/store/tests/soak.rs:1 — no finding; the soak's unwrap calls sit in an integration test…",
    ] {
        assert!(says_all_well(text), "{text:?}");
    }
    for text in [
        "a.rs:1 — none of the hooks fail open",
        "a.rs:1 — finely tuned",
        "a.rs:1 — if not addressed: none — x",
        "a b.rs:1 — fine; really",
        "see — fine; really",
        "a.rs:1",
    ] {
        assert!(!says_all_well(text), "{text:?}");
    }
}

#[test]
fn a_line_that_says_all_is_well_then_names_a_defect_is_no_note() {
    for text in [
        "src/a.rs:9 — none, the callers never check the Result — I3",
        "src/a.rs:9 — fine; but the unwrap on line 12 panics",
        "src/a.rs:9 — sound; However, a caller is missing",
        "src/a.rs:9 — no finding: though the guard can't hold",
        "src/a.rs:9 — fine — except the hook, which fails",
        "src/a.rs:9 — fine. Unless a pin is lost, yet it is",
        "src/a.rs:9 — none; still, there is no test for it",
        "src/a.rs:9 — fine: it cannot hold, it is unsafe",
        "src/a.rs:9 — the unwrap panics — fine",
        "src/a.rs:9 — if not addressed: a socket never closes — sound",
    ] {
        assert!(!says_all_well(text), "{text:?}");
        let got = split(&format!("{text}\noutcome: none — x"));
        assert!(got.unreadable.is_empty(), "{text:?}: {got:?}");
        assert_eq!(
            got.ignored,
            [Ignored {
                line: 1,
                text: text.to_owned(),
                reason: Reason::NoForm,
            }],
            "{text:?}"
        );
        assert_eq!(
            got.clean,
            format!("src/a.rs:9 — in no form: {text}\noutcome: none — x\n")
        );
    }
}

#[test]
fn a_defect_marker_is_a_whole_word_in_any_case() {
    for text in [
        "But",
        "it PANICS here",
        "the guard can’t hold",
        "there is No Test",
        "x, though",
    ] {
        assert!(defect_marked(text), "{text:?}");
    }
    for text in [
        "butter",
        "the soak's unwrap calls sit in an integration test outside the core",
        "stillborn",
        "no tests run",
        "notest",
        "",
    ] {
        assert!(!defect_marked(text), "{text:?}");
    }
}

#[test]
fn placeholder_reads_a_revision_or_withdrawal_at_no_real_place() {
    for text in [
        "withdrawn: docs/srs/… — x",
        "withdrawn: docs/srs/... — x",
        "withdrawn: … — x",
        "revised: <path>:<line> — if not addressed: x — I2",
        "Withdrawn: path:line — x",
        "withdrawn: `docs/srs/…` — x",
    ] {
        assert!(placeholder(text), "{text:?}");
    }
    for text in [
        "withdrawn: a.rs — no line",
        "docs/srs/… — if not addressed: x — I2",
        "revised: a.rs:4 — nit — x",
        // A place with its line is no placeholder, whatever it holds.
        "withdrawn: docs/srs/...:12 x",
        // A malformed revision is not set aside for a `<` or a `...`
        // somewhere before its first dash: it does not read.
        "revised: src/a.rs:3 <old> — if not addressed: x — I2",
        "revised: src/a.rs:3 ... — nit — x",
        "withdrawn: src/a.rs:3 and the rest... — x",
    ] {
        assert!(!placeholder(text), "{text:?}");
    }
}

#[test]
fn every_reason_reads_as_a_sentence_about_the_line() {
    for (reason, want) in [
        (Reason::AllWell, "says all is well, which is not a finding"),
        (
            Reason::WithdrewNothing,
            "notes a withdrawal that removed nothing",
        ),
        (
            Reason::Placeholder,
            "names a placeholder where its place belongs, not a file and line",
        ),
        (
            Reason::OffForm,
            "is a finding off its form, read as the finding it states",
        ),
        (
            Reason::NoForm,
            "is in no form, kept at its place for its generalist to weigh as it states",
        ),
    ] {
        assert_eq!(reason.to_string(), want);
    }
}

#[test]
fn a_derived_outcome_counts_the_findings_and_requests_the_lines_state() {
    assert_eq!(
        derived_outcome(""),
        "outcome: none — nothing stated in the run log"
    );
    assert_eq!(
        derived_outcome("I read it.\nwithdrawn: a.rs:1 — x\noutcome: findings — x"),
        "outcome: none — nothing stated in the run log"
    );
    assert_eq!(
        derived_outcome(&FIVE.join("\n")),
        "outcome: findings — 5 findings stated in the run log"
    );
}

#[test]
fn a_derived_outcome_names_the_lines_kept_in_no_form_beside_no_finding() {
    let kept = |n: usize| no_form("a.rs", n, &format!("a.rs:{n} — if not addressed: x"));

    assert_eq!(
        derived_outcome(&kept(1)),
        "outcome: none — no finding in its form stated in the run log, 1 line kept in no form \
         for its generalist"
    );
    assert_eq!(
        derived_outcome(&format!("{}\n{}", kept(1), kept(2))),
        "outcome: none — no finding in its form stated in the run log, 2 lines kept in no form \
         for its generalist"
    );
    assert_eq!(
        derived_outcome(&format!("{}\n{}", kept(1), FIVE[0])),
        "outcome: findings — 1 finding stated in the run log"
    );
}

#[test]
fn with_outcome_keeps_an_agreeing_answer_and_puts_the_derived_line_in_place_of_any_other() {
    let findings = format!("{}\noutcome: none — stale\n", FIVE[0]);
    for (clean, answer, want) in [
        (
            findings.as_str(),
            "I am done.\noutcome: findings — one hook.",
            "outcome: findings — one hook.",
        ),
        (
            findings.as_str(),
            "outcome: none — all holds.",
            "outcome: findings — 1 finding stated in the run log",
        ),
        (
            findings.as_str(),
            "I am done.",
            "outcome: findings — 1 finding stated in the run log",
        ),
        (
            "I read it.",
            "outcome: none — all holds.",
            "outcome: none — all holds.",
        ),
        (
            "I read it.",
            "outcome: findings — many",
            "outcome: none — nothing stated in the run log",
        ),
    ] {
        let got = with_outcome(clean, answer);

        let lines = clean
            .lines()
            .filter(|l| !l.starts_with("outcome:"))
            .chain([want])
            .map(|l| format!("{l}\n"))
            .collect::<String>();
        assert_eq!(got, lines, "{answer:?}");
        assert_eq!(stated_check(&got, None), None, "{answer:?}");
    }
}

#[test]
fn a_stated_check_still_names_a_line_that_does_not_read() {
    assert_eq!(
        stated_check("a.rs:1 — nit — x\noutcome: findings — x", None),
        Some(Problem::Malformed { line: 1 })
    );
}

#[test]
fn a_run_states_nothing_when_no_line_of_its_texts_is_one_and_it_gave_no_outcome() {
    let texts = |t: &[&str]| t.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();

    assert!(states_nothing(&[], ""));
    assert!(states_nothing(
        &texts(&["I read the diff.", "Now the context."]),
        "done"
    ));
    for stated in [
        "a.rs:1 — if not addressed: x — I2",
        "a.rs:1 — request: add a cap — why",
        "withdrawn: a.rs:1 — it holds",
        "revised: a.rs:1 — if not addressed: x — I2",
        "a.rs:1 — fine",
        "a.rs:1 — a line in no form",
        "outcome: none — all holds.",
    ] {
        assert!(
            !states_nothing(&texts(&["I read it.", stated]), ""),
            "{stated}"
        );
    }
    assert!(!states_nothing(&[], "outcome: none — all holds."));
}

#[test]
fn the_outcome_of_a_run_cut_before_it_stated_anything_says_so_and_reads() {
    let report = with_outcome("I read it.\n", CUT_BEFORE_STATING);

    assert_eq!(report, format!("I read it.\n{CUT_BEFORE_STATING}\n"));
    assert_eq!(stated_check(&report, None), None);
    assert!(CUT_BEFORE_STATING.contains("no clean review"));
}
