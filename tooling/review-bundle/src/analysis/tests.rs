use super::*;
use std::path::PathBuf;

fn req(id: &str, text: &str) -> srs::Requirement {
    srs::Requirement {
        id: id.into(),
        priority: "P0".into(),
        verify: "T".into(),
        traces: vec!["I1".into()],
        text: text.into(),
        path: "docs/srs/05.md".into(),
        line: 3,
        lines: 3,
    }
}

fn sc(id: &str, pending: bool) -> scenario::Scenario {
    scenario::Scenario {
        path: PathBuf::from("features/record.feature"),
        line: 7,
        name: format!("{id} works"),
        id: id.into(),
        priority: "P0".into(),
        invariants: vec!["I1".into()],
        pending,
        steps: vec!["a step".into()],
        ..scenario::Scenario::default()
    }
}

const ADR: &str = "docs/adr/ADR-2610111200-invariant.md";

fn record(status: &str, body: &str) -> String {
    format!(
        "---\nid: ADR-2610111200\ntitle: \"t\"\nstatus: {status}\nsummary: >-\n  s\n---\n# ADR-2610111200: t\n\n{body}\n"
    )
}

fn base() -> Snapshot {
    Snapshot {
        requirements: vec![
            req("REC-01", "Ingest."),
            req("REC-02", "Link."),
            req("PRV-10", "Certify."),
            req(
                "ENG-11",
                "Coverage MUST be ≥ 90% for security-sensitive crates (`pin`, `search`) and more.",
            ),
            req(
                "ENG-29",
                "A change to an invariant, or to a requirement marked for I2 review (PRV-10, PRV-11), MUST land with an ADR.",
            ),
        ],
        scenarios: vec![sc("REC-01", false), sc("REC-02", true), sc("PRV-10", true)],
        codeowners: "/docs/srs/ @owner\n/crates/*/Cargo.toml @owner\n".into(),
        invariants: "I1".into(),
        decisions: BTreeMap::new(),
    }
}

fn header(path: &str) -> String {
    format!("diff --git a/{path} b/{path}\n")
}

#[test]
fn class_names_are_the_ones_the_workflow_reads() {
    assert_eq!(
        [Class::Light, Class::Standard, Class::Deep].map(Class::name),
        ["light", "standard", "deep"]
    );
}

#[test]
fn analyse_routes_by_the_paths_that_changed() {
    let cases = [
        (vec!["docs/guide.md", "README.md"], Class::Light),
        (vec!["plan/x/plan.md", "README.md"], Class::Standard),
        (vec!["docs/domain-model/run.md"], Class::Standard),
        (vec![], Class::Standard),
        (
            vec!["plan/x/plan.md", "crates/parinn/src/lib.rs"],
            Class::Standard,
        ),
        (vec!["README.md", "docs/srs/05.md"], Class::Deep),
        (vec!["crates/pinx/Cargo.toml"], Class::Deep),
    ];
    for (paths, want) in cases {
        let diff: String = paths.iter().map(|p| header(p)).collect();
        let got = analyse(&base(), &base(), &diff, &[]);
        assert_eq!(got.class, want, "{paths:?}");
        assert_eq!(got.class == Class::Deep, !got.owned.is_empty(), "{paths:?}");
        assert!(got.unparsed.is_empty(), "{paths:?}");
    }
}

#[test]
fn what_lands_on_the_review_alone_reviews_deep_with_no_code_owner() {
    for (path, want) in [
        ("docs/srs/05.md", Class::Deep),
        ("docs/adr/ADR-2610111200-x.md", Class::Deep),
        ("features/record.feature", Class::Deep),
        ("features/notes.md", Class::Deep),
        ("Cargo.toml", Class::Deep),
        ("crates/pinx/Cargo.toml", Class::Deep),
        ("crates/pinx/clippy.toml", Class::Deep),
        ("mise.lock", Class::Deep),
        ("SECURITY.md", Class::Deep),
        ("deny.toml", Class::Deep),
        ("codecov.yml", Class::Deep),
        ("rust-toolchain.toml", Class::Deep),
        ("mise.toml", Class::Deep),
        ("mise.dev.toml", Class::Deep),
        ("mise.dev.lock", Class::Deep),
        ("DEPENDENCIES.md", Class::Deep),
        ("docs/SECURITY.md.txt", Class::Standard),
        ("x/docs/srs/05.md", Class::Light),
        ("docs/srs.md", Class::Light),
    ] {
        let unowned = Snapshot {
            codeowners: String::new(),
            ..base()
        };
        let got = analyse(&unowned, &unowned, &header(path), &[]);
        assert_eq!(got.class, want, "{path}");
        assert!(got.owned.is_empty(), "{path}");
    }
}

#[test]
fn code_with_no_code_owner_reviews_deep_when_it_gates_or_is_security_sensitive() {
    for (path, want) in [
        ("tooling/drift/src/cases.rs", Class::Deep),
        ("crates/pin/src/lib.rs", Class::Deep),
        ("crates/search/src/a/b.rs", Class::Deep),
        ("crates/parinn/tests/reach.rs", Class::Deep),
        ("crates/pinx/src/lib.rs", Class::Standard),
        ("crates/parinn/tests/other.rs", Class::Standard),
        ("x/tooling/a.rs", Class::Standard),
    ] {
        let got = analyse(&base(), &base(), &header(path), &[]);
        assert_eq!(got.class, want, "{path}");
        assert!(got.owned.is_empty(), "{path}");
    }
}

#[test]
fn security_crates_come_from_eng_11() {
    assert_eq!(
        security_crates(&base()),
        Some(["pin", "search"].map(str::to_owned).to_vec())
    );

    for text in [
        "No list.",
        "security-sensitive crates (`a`",
        "security-sensitive crates ()",
    ] {
        let mut snap = base();
        snap.requirements = vec![req("ENG-11", text)];
        assert_eq!(security_crates(&snap), None, "{text}");
    }
    let mut snap = base();
    snap.requirements.clear();
    assert_eq!(security_crates(&snap), None);
}

#[test]
fn an_eng_11_that_names_no_crate_fails_closed_and_says_so() {
    let mut main = base();
    main.requirements.retain(|r| r.id != "ENG-11");
    main.requirements
        .push(req("ENG-11", "Coverage MUST be ≥ 90%."));

    let got = analyse(&main, &main, &header("crates/store/src/lib.rs"), &[]);

    assert_eq!(got.class, Class::Deep);
    assert_eq!(
        got.dispatch[dispatch::SECURITY_DEEP],
        ["persona-security-officer"].map(str::to_owned).into()
    );
    assert_eq!(
        got.findings,
        [Finding {
            path: "docs/srs/05.md".into(),
            line: 0,
            severity: NIT,
            body: NO_SECURITY_CRATES.into(),
        }]
    );

    main.requirements.retain(|r| r.id != "ENG-11");
    let got = analyse(&main, &main, &header("README.md"), &[]);
    assert_eq!(got.findings[0].path, "docs/srs");
    assert_eq!(got.class, Class::Light);
}

#[test]
fn analyse_finds_nothing_in_an_unchanged_tree() {
    let got = analyse(&base(), &base(), &header("README.md"), &[]);

    assert!(got.requirements.is_empty());
    assert!(got.scenarios.is_empty());
    assert!(got.touched.is_empty());
    assert!(got.findings.is_empty());
    assert_eq!(got.paths, ["README.md"]);
}

#[test]
fn analyse_reads_added_removed_and_changed_requirements() {
    let mut head = base();
    head.requirements[0].text = "Ingest every transcript.".into();
    head.requirements[1].line = 40;
    head.requirements.remove(2);
    head.requirements.push(req("REC-03", "Index."));

    let got = analyse(&base(), &head, "", &[]);

    assert_eq!(
        got.requirements,
        BTreeMap::from([
            ("PRV-10".to_owned(), Change::Removed),
            ("REC-01".to_owned(), Change::Changed),
            ("REC-03".to_owned(), Change::Added),
        ])
    );
}

#[test]
fn analyse_reads_scenario_changes_and_mentions_into_the_touched_ids() {
    let mut head = base();
    head.scenarios[1].steps.push("another".into());
    let diff = format!(
        "{}+see REC-01 and NFR-99\n",
        header("crates/parinn/src/lib.rs")
    );

    let got = analyse(&base(), &head, &diff, &[]);

    assert_eq!(
        got.scenarios,
        BTreeMap::from([("REC-02".to_owned(), Change::Changed)])
    );
    assert_eq!(got.touched, ["REC-01", "REC-02"]);
}

#[test]
fn analyse_names_the_touched_ids_each_changed_file_holds_or_names() {
    let mut head = base();
    head.requirements[0].text = "Ingest every transcript.".into();
    head.requirements.remove(2);
    head.scenarios.remove(2);
    head.scenarios[1].steps.push("another".into());
    let diff = format!(
        "{}+see REC-01, ENG-29 and NFR-99\n{}+x\n",
        header("crates/parinn/src/lib.rs"),
        header("README.md")
    );

    let got = analyse(&base(), &head, &diff, &[]);

    let ids = |ids: &[&str]| {
        ids.iter()
            .map(|id| (*id).to_owned())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        got.named,
        BTreeMap::from([
            (
                "crates/parinn/src/lib.rs".to_owned(),
                ids(&["ENG-29", "REC-01"])
            ),
            ("docs/srs/05.md".to_owned(), ids(&["PRV-10", "REC-01"])),
            (
                "features/record.feature".to_owned(),
                ids(&["PRV-10", "REC-02"])
            ),
        ])
    );
}

#[test]
fn analyse_refuses_a_live_scenario_removed_or_pended_again() {
    let mut head = base();
    head.scenarios[0].pending = true;
    let pended = analyse(&base(), &head, "", &[]);
    head.scenarios.remove(0);
    let removed = analyse(&base(), &head, "", &[]);

    assert_eq!(
        pended.findings,
        [Finding {
            path: "features/record.feature".into(),
            line: 7,
            severity: BLOCKING,
            body: "the REC-01 scenario is live on main and this change puts it back on @pending"
                .into(),
        }]
    );
    assert_eq!(removed.findings, [removal("REC-01")]);
}

/// The finding for a live scenario of `base()` that the change removes.
fn removal(id: &str) -> Finding {
    Finding {
        path: "features/record.feature".into(),
        line: 7,
        severity: BLOCKING,
        body: format!("the {id} scenario is live on main and this change removes it"),
    }
}

#[test]
fn analyse_refuses_a_live_scenario_retagged_to_another_id() {
    let mut head = base();
    head.scenarios[0].id = "REC-09".into();
    head.scenarios[0].path = "features/other.feature".into();
    head.scenarios[0].line = 30;

    let got = analyse(&base(), &head, "", &[]);

    assert_eq!(got.findings, [removal("REC-01")]);
}

#[test]
fn analyse_reads_an_unparsed_header_as_deep_and_names_it() {
    let bad = "diff --git \"a/x\" y";
    let diff = format!("{}{bad}\n", header("README.md"));

    let got = analyse(&base(), &base(), &diff, &[]);

    assert_eq!(got.class, Class::Deep);
    assert!(got.owned.is_empty());
    assert_eq!(got.unparsed, [bad]);
    assert_eq!(got.paths, ["README.md"]);
    assert_eq!(
        got.findings,
        [Finding {
            path: bad.into(),
            line: 0,
            severity: NIT,
            body: "the paths this diff header names do not read, so the review class is deep"
                .into(),
        }]
    );
}

#[test]
fn analyse_flags_each_file_that_lifts_a_ban() {
    let diff = format!(
        "+#[allow(clippy::disallowed_methods)] before any header\n{}+#[allow(clippy::disallowed_types)]\n+#![expect(clippy::disallowed_methods)]\n-#[allow(clippy::disallowed_types)]\n{}+ a line\n",
        header("crates/parinn/src/a.rs"),
        header("crates/parinn/src/b.rs")
    );

    let got = analyse(&base(), &base(), &diff, &[]);

    assert_eq!(
        got.findings,
        [Finding {
            path: "crates/parinn/src/a.rs".into(),
            line: 0,
            severity: NIT,
            body: "lifts a reach or determinism ban: weigh its reason".into(),
        }]
    );
}

#[test]
fn lifts_a_ban_reads_the_lint_and_the_groups_that_hold_it() {
    for line in [
        "#[allow(clippy::disallowed_methods)]",
        "#![allow(clippy::style)]",
        "#[expect(clippy::all, reason = \"r\")]",
    ] {
        assert!(lifts_a_ban(line), "{line}");
    }
    for line in [
        "#[allow(clippy::allow_attributes)]",
        "#[allow(clippy::styled)]",
        "x",
    ] {
        assert!(!lifts_a_ban(line), "{line}");
    }
}

#[test]
fn analyse_lets_a_pending_scenario_go_live_or_go() {
    let mut head = base();
    head.scenarios[1].pending = false;
    head.scenarios.remove(2);

    assert!(analyse(&base(), &head, "", &[]).findings.is_empty());
}

/// The findings and the ENG-29 record when `head` holds `adr` at
/// [`ADR`], the diff changes `paths` and the stakeholder `consent`s.
fn guarded(
    head: &mut Snapshot,
    adr: Option<String>,
    paths: &[&str],
    consent: bool,
) -> (Vec<Finding>, Option<Record>) {
    if let Some(body) = adr {
        head.decisions.insert(ADR.into(), body);
    }
    let diff: String = paths.iter().map(|p| header(p)).collect();
    let comments: Vec<String> = if consent {
        vec!["ok".into()]
    } else {
        Vec::new()
    };
    let got = analyse(&base(), head, &diff, &comments);
    let eng_29 = got
        .findings
        .into_iter()
        .filter(|f| !f.body.contains("ENG-21"));
    (eng_29.collect(), got.eng_29_record)
}

/// The ENG-29 finding at `path` with `body`.
fn eng_29_finding(path: &str, body: &str) -> Finding {
    Finding {
        path: path.into(),
        line: 0,
        severity: BLOCKING,
        body: body.into(),
    }
}

/// `base()` with PRV-10 changed.
fn prv_10_changed() -> Snapshot {
    let mut head = base();
    head.requirements[2].text = "Certify, now differently.".into();
    head
}

#[test]
fn analyse_asks_eng_29_s_record_and_consent_for_an_invariant_change() {
    let (findings, record) = guarded(&mut base(), None, &[INVARIANTS], false);

    // One finding a cause: the record is the change's to bring, the
    // consent the stakeholder's to give in a comment.
    assert_eq!(
        findings,
        [
            eng_29_finding(
                INVARIANTS,
                "this change touches an invariant (ENG-29), but no accepted ADR under docs/adr that this change changes names ENG-29 and invariant"
            ),
            eng_29_finding(
                INVARIANTS,
                "this change touches an invariant (ENG-29), but no stakeholder comment consents to it"
            ),
        ]
    );
    assert_eq!(record, None);
}

#[test]
fn analyse_reads_an_invariant_change_from_the_trees_whatever_the_diff_names() {
    let mut head = base();
    head.invariants = "I1, rewritten".into();

    let (findings, _) = guarded(&mut head, None, &["docs/notes.md"], true);

    assert_eq!(
        findings,
        [eng_29_finding(
            INVARIANTS,
            "this change touches an invariant (ENG-29), but no accepted ADR under docs/adr that this change changes names ENG-29 and invariant"
        )]
    );
}

#[test]
fn analyse_names_the_invariant_and_the_marked_requirement_together() {
    let (findings, _) = guarded(
        &mut prv_10_changed(),
        None,
        &[INVARIANTS, "docs/srs/05.md"],
        true,
    );

    assert_eq!(
        findings,
        [eng_29_finding(
            INVARIANTS,
            "this change touches an invariant, PRV-10 (ENG-29), but no accepted ADR under docs/adr that this change changes names ENG-29, invariant and PRV-10"
        )]
    );
}

#[test]
fn analyse_asks_eng_29_s_record_for_a_requirement_marked_for_i2_review() {
    let mut other = base();
    other.requirements[0].text = "Changed, but not marked.".into();

    let (findings, _) = guarded(&mut prv_10_changed(), None, &["docs/srs/05.md"], true);

    assert_eq!(
        findings,
        [eng_29_finding(
            "docs/srs/05.md",
            "this change touches PRV-10 (ENG-29), but no accepted ADR under docs/adr that this change changes names ENG-29 and PRV-10"
        )]
    );
    assert!(
        guarded(&mut other, None, &["docs/srs/05.md"], false)
            .0
            .is_empty()
    );
}

#[test]
fn analyse_asks_eng_29_s_record_for_a_change_to_eng_29_itself() {
    let mut head = base();
    let own = head.requirements.len() - 1;
    head.requirements[own].text = "A change to an invariant MUST land with an ADR.".into();

    let (findings, _) = guarded(&mut head.clone(), None, &["docs/srs/10.md"], false);
    let adr = record("accepted", "ENG-29: it changes, approved.");
    let (with_record, record) = guarded(&mut head, Some(adr), &[ADR], true);

    assert_eq!(
        findings,
        [
            eng_29_finding(
                &requirement_path(&base(), "ENG-29").unwrap(),
                "this change touches ENG-29 itself (ENG-29), but no accepted ADR under docs/adr that this change changes names ENG-29"
            ),
            eng_29_finding(
                &requirement_path(&base(), "ENG-29").unwrap(),
                "this change touches ENG-29 itself (ENG-29), but no stakeholder comment consents to it"
            ),
        ]
    );
    assert!(with_record.is_empty());
    assert!(record.is_some());
}

#[test]
fn analyse_places_a_removed_marked_requirement_where_main_had_it() {
    let mut head = base();
    head.requirements.remove(2);

    let (findings, _) = guarded(&mut head, None, &[], true);

    assert_eq!(findings[0].path, "docs/srs/05.md");
}

#[test]
fn analyse_is_not_satisfied_by_a_record_without_eng_29() {
    let adr = record(
        "accepted",
        "Approved until a security reviewer is named; invariant PRV-10.",
    );

    let (findings, record) = guarded(
        &mut prv_10_changed(),
        Some(adr),
        &["docs/srs/05.md", ADR],
        true,
    );

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(record, None);
}

#[test]
fn analyse_asks_consent_beside_an_accepted_record() {
    let adr = record("accepted", "ENG-29: PRV-10 changes, approved.");

    let (findings, record) = guarded(
        &mut prv_10_changed(),
        Some(adr),
        &["docs/srs/05.md", ADR],
        false,
    );

    assert_eq!(
        findings,
        [eng_29_finding(
            "docs/srs/05.md",
            "this change touches PRV-10 (ENG-29), but no stakeholder comment consents to it"
        )]
    );
    // The record is named whatever the comments say: an agent reads it,
    // and what an agent reads does not turn on a comment.
    assert_eq!(
        record,
        Some(Record {
            path: ADR.into(),
            summary: "s".into(),
        })
    );
}

#[test]
fn analyse_sets_apart_each_finding_that_turns_on_consent_whatever_the_comments_say() {
    // A guarded change with its record, on a stakeholder path, that
    // lengthens the size list: all three findings that wait on a comment.
    let list = size_list::SIZE_LIST;
    let mut head = base();
    head.decisions.insert(
        ADR.into(),
        record("accepted", "ENG-29: an invariant changes, approved."),
    );
    let diff = format!(
        "{}{}{}--- a/{list}\n+++ b/{list}\n+new.rs 1001\n",
        header(INVARIANTS),
        header(ADR),
        header(list)
    );
    let shown = |a: &Analysis| -> Vec<Finding> {
        a.findings
            .iter()
            .filter(|f| !a.on_consent.contains(f))
            .cloned()
            .collect()
    };

    let without = analyse(&base(), &head, &diff, &[]);
    let with = analyse(
        &base(),
        &head,
        &diff,
        &[format!("I consent to docs/srs/ and {list}.")],
    );

    let ids = |a: &Analysis| -> Vec<&str> {
        a.on_consent
            .iter()
            .map(|f| {
                ["ENG-21", "ENG-29", "ENG-34"]
                    .into_iter()
                    .find(|id| f.body.contains(&format!("({id})")))
                    .unwrap_or("none")
            })
            .collect()
    };
    assert_eq!(ids(&without), ["ENG-29", "ENG-21", "ENG-34"]);
    assert_eq!(ids(&with), ["ENG-21", "ENG-34"]);
    for a in [&without, &with] {
        assert!(a.on_consent.iter().all(|f| a.findings.contains(f)));
    }
    assert!(without.on_consent.iter().all(|f| f.severity == BLOCKING));
    assert!(with.on_consent.iter().all(|f| f.severity == NIT));
    assert_eq!(shown(&without), shown(&with));
    assert_eq!(without.eng_29_record, with.eng_29_record);
    assert!(with.eng_29_record.is_some());
}

#[test]
fn analyse_takes_an_accepted_record_and_consent() {
    let adr = record(
        "accepted",
        "ENG-29: PRV-10 and an invariant change, approved.",
    );

    let (findings, record) = guarded(
        &mut prv_10_changed(),
        Some(adr),
        &[INVARIANTS, "docs/srs/05.md", ADR],
        true,
    );

    assert!(findings.is_empty(), "{findings:?}");
    assert_eq!(
        record,
        Some(Record {
            path: ADR.into(),
            summary: "s".into(),
        })
    );
}

#[test]
fn analyse_takes_only_an_accepted_record_naming_every_guarded_id() {
    let paths = [INVARIANTS, "docs/srs/05.md", ADR];
    let count = |body: String| {
        guarded(&mut prv_10_changed(), Some(body), &paths, true)
            .0
            .len()
    };

    assert_eq!(count(record("proposed", "ENG-29 PRV-10 invariant")), 1);
    assert_eq!(count(record("accepted", "ENG-29 invariant")), 1);
    assert_eq!(count(record("accepted", "ENG-29 PRV-10")), 1);
    assert_eq!(count(record("accepted", "ENG-290 PRV-10 invariant")), 1);
    assert_eq!(count("no front matter".into()), 1);
}

#[test]
fn analyse_takes_only_a_record_the_change_touches() {
    let adr = record("accepted", "ENG-29 invariant");

    assert_eq!(
        guarded(&mut base(), Some(adr), &[INVARIANTS], true).0.len(),
        1
    );
}

#[test]
fn analyse_ignores_a_deleted_record() {
    let (findings, record) = guarded(&mut base(), None, &[INVARIANTS, ADR], true);

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(record, None);
}

#[test]
fn marked_for_i2_review_reads_eng_29() {
    assert_eq!(marked_for_i2_review(&base()), ["PRV-10", "PRV-11"]);
    let mut without = base();
    without.requirements.pop();
    assert!(marked_for_i2_review(&without).is_empty());
}

#[test]
fn and_list_joins_with_a_final_and() {
    assert_eq!(and_list(&[]), "");
    assert_eq!(and_list(&["a"]), "a");
    assert_eq!(and_list(&["a", "b", "c"]), "a, b and c");
}

#[test]
fn analyse_dispatches_by_path_and_by_the_requirements_the_diff_names() {
    let mut head = base();
    let mut added = req("REC-03", "New.");
    added.path = "docs/srs/06-security.md".into();
    head.requirements.push(added);
    let diff = format!("{}+REC-01 REC-03\n", header("crates/pin/src/lib.rs"));

    let got = analyse(&base(), &head, &diff, &[]);

    assert_eq!(
        got.dispatch[dispatch::SPEC_DEEP],
        ["srs-05", "srs-security"].map(str::to_owned).into()
    );
    assert_eq!(
        got.dispatch[dispatch::CODE_DEEP],
        ["lang-rust", "performance", "test-engineer-unit"]
            .map(str::to_owned)
            .into()
    );
    assert_eq!(
        got.dispatch[dispatch::SECURITY_DEEP],
        ["persona-security-officer"].map(str::to_owned).into()
    );
    let lib = BTreeSet::from(["crates/pin/src/lib.rs".to_owned()]);
    assert_eq!(got.scopes["lang-rust"], lib);
    assert_eq!(got.scopes["srs-security"], lib);
    assert_eq!(got.scopes.len(), 6, "{:?}", got.scopes);
}

#[test]
fn a_review_below_deep_keeps_the_normal_generalists() {
    let got = analyse(&base(), &base(), &header("crates/parinn/src/main.rs"), &[]);

    assert_eq!(got.class, Class::Standard);
    assert!(
        got.dispatch.contains_key(dispatch::CODE),
        "{:?}",
        got.dispatch
    );
    assert!(!got.dispatch.contains_key(dispatch::CODE_DEEP));
}

#[test]
fn a_requirement_markdown_only_quotes_brings_no_specialist() {
    let mut head = base();
    let mut quoted = req("REC-03", "New.");
    quoted.path = "docs/srs/06-security.md".into();
    head.requirements.push(quoted.clone());
    let mut main = base();
    main.requirements.push(quoted);
    let diff = format!("{}+ quotes REC-03\n", header("docs/notes.md"));

    let got = analyse(&main, &main, &diff, &[]);

    assert!(
        got.touched.contains(&"REC-03".to_owned()),
        "{:?}",
        got.touched
    );
    assert!(
        !got.dispatch.values().flatten().any(|s| s == "srs-security"),
        "{:?}",
        got.dispatch
    );
}

#[test]
fn a_change_no_rule_routes_dispatches_one_generalist() {
    let got = analyse(&base(), &base(), "", &[]);

    assert_eq!(
        got.dispatch,
        BTreeMap::from([(dispatch::CODE.to_owned(), BTreeSet::new())])
    );
}

#[test]
fn a_deep_review_no_rule_routes_dispatches_its_deep_generalist() {
    let got = analyse(&base(), &base(), &header("crates/pin/Cargo.toml"), &[]);

    assert_eq!(got.class, Class::Deep);
    assert!(got.dispatch.contains_key(dispatch::CODE_DEEP));
    assert!(!got.dispatch.contains_key(dispatch::CODE));
}

/// The ENG-21 finding at `path` with `severity` and `body`.
fn eng_21_finding(severity: &'static str, path: &str, body: &str) -> Finding {
    Finding {
        path: path.into(),
        line: 0,
        severity,
        body: body.into(),
    }
}

#[test]
fn a_stakeholder_path_without_consent_blocks_naming_the_paths() {
    let diff = format!("{}{}", header("docs/srs/a.md"), header("docs/srs/b.md"));

    let got = analyse(&base(), &base(), &diff, &[]);

    assert!(
        got.findings.contains(&eng_21_finding(
            BLOCKING,
            "docs/srs/a.md",
            "this change touches paths CODEOWNERS assigns (ENG-21) that no stakeholder \
             comment names, so none consents to them: docs/srs/a.md, docs/srs/b.md"
        )),
        "{:?}",
        got.findings
    );
}

#[test]
fn a_comment_that_names_no_owned_path_consents_to_none() {
    let got = analyse(
        &base(),
        &base(),
        &header("docs/srs/a.md"),
        &["I consent to the SRS change".into()],
    );

    assert!(
        got.findings.contains(&eng_21_finding(
            BLOCKING,
            "docs/srs/a.md",
            "this change touches paths CODEOWNERS assigns (ENG-21) that no stakeholder \
             comment names, so none consents to them: docs/srs/a.md"
        )),
        "{:?}",
        got.findings
    );
}

#[test]
fn a_stakeholder_path_with_consent_is_a_nit() {
    let got = analyse(
        &base(),
        &base(),
        &header("docs/srs/a.md"),
        &["Consent for docs/srs/.".into()],
    );

    assert!(
        got.findings.contains(&eng_21_finding(
            NIT,
            "docs/srs/a.md",
            "this change touches paths CODEOWNERS assigns (docs/srs/a.md) (ENG-21), \
             and a stakeholder comment names each of them, consenting to it"
        )),
        "{:?}",
        got.findings
    );
}

#[test]
fn each_owned_path_needs_a_comment_that_names_it() {
    let diff = format!(
        "{}{}{}",
        header("crates/pin/Cargo.toml"),
        header("docs/srs/a.md"),
        header("docs/srs/b.md")
    );
    let one = ["ok for `docs/srs/a.md`".to_owned()];
    let both = [
        one[0].clone(),
        "and crates/*/Cargo.toml, docs/srs/b.md.".to_owned(),
    ];

    let partly = analyse(&base(), &base(), &diff, &one);
    let fully = analyse(&base(), &base(), &diff, &both);

    assert!(
        partly.findings.contains(&eng_21_finding(
            BLOCKING,
            "crates/pin/Cargo.toml",
            "this change touches paths CODEOWNERS assigns (ENG-21) that no stakeholder \
             comment names, so none consents to them: crates/pin/Cargo.toml, docs/srs/b.md"
        )),
        "{:?}",
        partly.findings
    );
    let eng_21: Vec<&Finding> = fully
        .findings
        .iter()
        .filter(|f| f.body.contains("ENG-21"))
        .collect();
    assert_eq!(eng_21.len(), 1, "{eng_21:?}");
    assert_eq!(eng_21[0].severity, NIT);
}

#[test]
fn the_eng_21_finding_lists_ten_unconsented_paths_and_counts_the_rest() {
    let diff: String = (0..12)
        .map(|i| header(&format!("docs/srs/{i:02}.md")))
        .collect();

    let got = analyse(&base(), &base(), &diff, &[]);

    let listed: Vec<String> = (0..10).map(|i| format!("docs/srs/{i:02}.md")).collect();
    assert!(
        got.findings.contains(&eng_21_finding(
            BLOCKING,
            "docs/srs/00.md",
            &format!(
                "this change touches paths CODEOWNERS assigns (ENG-21) that no stakeholder \
                 comment names, so none consents to them: {} and 2 more",
                listed.join(", ")
            )
        )),
        "{:?}",
        got.findings
    );
}

#[test]
fn a_change_without_a_stakeholder_path_has_no_eng_21_finding() {
    let got = analyse(&base(), &base(), &header("crates/parinn/src/main.rs"), &[]);

    assert!(got.findings.iter().all(|f| !f.body.contains("ENG-21")));
}

#[test]
fn a_lengthened_size_list_needs_a_comment_that_names_it() {
    let list = size_list::SIZE_LIST;
    let diff = format!("{}-a.rs 1100\n+a.rs 1101\n", header(list));
    let blocks = |consents: &[String]| {
        let got = analyse(&base(), &base(), &diff, consents);
        got.findings
            .iter()
            .any(|f| f.path == list && f.severity == BLOCKING && f.body.contains("(ENG-34)"))
    };

    assert!(blocks(&[]));
    assert!(blocks(&["Consent for docs/srs/.".into()]));
    assert!(!blocks(&[format!("consenting: {list}")]));
}
