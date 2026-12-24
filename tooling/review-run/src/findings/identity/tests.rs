use super::*;

fn finding(path: &str, line: i64, body: &str) -> Finding {
    Finding {
        path: path.to_owned(),
        line,
        severity: "blocking".to_owned(),
        body: body.to_owned(),
    }
}

#[test]
fn a_consequence_normalises_its_case_markup_spaces_and_closing_punctuation() {
    assert_eq!(
        normalise("  The **Gate**  posts\tan `unread` report.  "),
        "the gate posts an unread report"
    );
    assert_eq!(normalise("** x"), "x");
}

#[test]
fn ids_are_requirement_ids_and_invariants_alone() {
    assert_eq!(
        ids("breaks ENG-28, I2 and I10 — not lang-rust, I, ENG-, -2, Ix or eng-1"),
        ["ENG-28", "I2", "I10"]
    );
}

#[test]
fn a_finding_s_identity_ignores_its_line_its_markup_and_its_source() {
    let a = finding(
        "src/a.rs",
        3,
        "the gate posts an unread report (ENG-28, I2) — lang-rust",
    );
    let b = finding(
        "src/a.rs",
        90,
        "The **gate** posts an  unread report (ENG-28, I2). — test-engineer-unit",
    );

    assert_eq!(of_finding(&a), of_finding(&b));
    assert_eq!(of_finding(&a).ids, ["ENG-28", "I2"]);
    assert_eq!(of_finding(&a).consequence.len(), 64);
}

#[test]
fn a_dash_inside_the_sentence_keeps_two_findings_apart() {
    for pair in [
        [
            "the check is skipped — on a fork (ENG-1)",
            "the check is skipped — once the token expires (ENG-1)",
        ],
        // One word after the dash is no source when it names no agent.
        [
            "the check is skipped — silently (ENG-1)",
            "the check is skipped — twice (ENG-1)",
        ],
    ] {
        for source in ["", " — lang-rust"] {
            let [a, b] = pair.map(|said| {
                let f = finding("ci.yml", 3, &format!("{said}{source}"));
                of_finding(&f)
            });

            assert_eq!(a.ids, b.ids);
            assert_ne!(a, b, "{pair:?} {source:?}");
            assert_ne!(a.handle(), b.handle(), "{pair:?} {source:?}");
        }
    }
}

#[test]
fn a_source_is_no_part_of_the_consequence_however_an_agent_or_the_review_writes_it() {
    let said = "the check is skipped — on a fork (ENG-1)";
    let want = of_finding(&finding("ci.yml", 3, said));
    for source in [
        "mine",
        "review-code",
        "review-security-deep",
        "performance",
        "domain-model-record",
        "`lang-rust`.",
        "**Lang-rust**",
        "lang-rust, test-engineer-unit",
        "persona-security-officer, placed by review-security-deep",
        "lang-gherkin (my reading)",
        "lang-rust (both findings at this line), confirmed by review-code",
        "srs-security (kept from a requirement request, so a nit)",
        "mine (reported as major)",
    ] {
        let f = finding("ci.yml", 3, &format!("{said} — {source}"));

        assert_eq!(of_finding(&f), want, "{source}");
    }
}

#[test]
fn another_path_ids_or_consequence_is_another_finding() {
    let a = of_finding(&finding("src/a.rs", 3, "x breaks I2 — mine"));
    for other in [
        finding("src/b.rs", 3, "x breaks I2 — mine"),
        finding("src/a.rs", 3, "x breaks I3 — mine"),
        finding("src/a.rs", 3, "y breaks I2 — mine"),
    ] {
        assert_ne!(a, of_finding(&other), "{other:?}");
    }
    assert_eq!(
        Fid::new("p", vec!["I2".to_owned(), "I2".to_owned()], "x").ids,
        ["I2"]
    );
}

#[test]
fn a_finding_s_handle_is_short_stable_and_its_identity_s_alone() {
    let a = of_finding(&finding("src/a.rs", 3, "x breaks I2 — lang-rust"));
    let handle = a.handle();

    assert_eq!((handle.len(), HANDLE_LEN), (16, 16));
    assert!(handle.bytes().all(|b| b.is_ascii_hexdigit()), "{handle}");
    let moved = of_finding(&finding("src/a.rs", 90, "X breaks I2. — mine"));
    assert_eq!(moved.handle(), handle);
    for other in [
        finding("src/b.rs", 3, "x breaks I2 — lang-rust"),
        finding("src/a.rs", 3, "x breaks I3 — lang-rust"),
        finding("src/a.rs", 3, "y breaks I2 — lang-rust"),
    ] {
        assert_ne!(of_finding(&other).handle(), handle, "{other:?}");
    }
}
