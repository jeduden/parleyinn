use std::fs;
use std::path::Path;

use testkit::TempDir;

use super::*;

fn tree(root: &Path) {
    let write = |rel: &str, body: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    write("docs/srs/06-security.md", "# 6\n");
    write("docs/domain-model/index.md", "# hub\n");
    write(".claude/agents/lang-rust.md", "rust v1\n");
    write(".claude/agents/review-code.md", "code v1\n");
    write(".claude/agents/review-code-deep.md", "deep v1\n");
    write(".claude/skills/review/SKILL.md", "skill v1\n");
    write(
        "tooling/review-eval/cases/lang-rust/unwrap.toml",
        "case v1\n",
    );
    write(
        "tooling/review-eval/cases/review-code/keeps.toml",
        "case v1\n",
    );
}

#[test]
fn between_names_each_changed_component_and_why() {
    let base = TempDir::new().unwrap();
    let head = TempDir::new().unwrap();
    tree(base.path());
    tree(head.path());
    let h = |rel: &str, body: &str| {
        let path = head.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    h(".claude/agents/lang-rust.md", "rust v2\n");
    h(".claude/agents/lang-toml.md", "toml v1\n");
    // A skill is no reviewer component: changing one plans nothing.
    h(".claude/skills/review/SKILL.md", "skill v2\n");
    h(
        "tooling/review-eval/cases/review-code/keeps.toml",
        "case v2\n",
    );
    fs::create_dir_all(
        head.path()
            .join("tooling/review-eval/cases/lang-rust/notes"),
    )
    .unwrap();

    let got = between(base.path(), head.path()).unwrap();

    assert_eq!(
        got,
        vec![
            Planned::new("lang-rust".to_owned(), "instructions changed".to_owned()),
            Planned::new("lang-toml".to_owned(), "new component".to_owned()),
            Planned::new("review-code".to_owned(), "cases changed".to_owned()),
            Planned::new("review-code-deep".to_owned(), "cases changed".to_owned()),
        ]
    );
}

#[test]
fn between_plans_nothing_for_the_same_tree() {
    let base = TempDir::new().unwrap();
    tree(base.path());

    assert_eq!(between(base.path(), base.path()), Ok(Vec::new()));
}

#[test]
fn between_fails_on_a_head_without_the_sections() {
    let base = TempDir::new().unwrap();
    let head = TempDir::new().unwrap();
    tree(base.path());

    let err = between(base.path(), head.path()).unwrap_err();

    assert!(err.starts_with("read docs/srs: "), "{err}");
}

#[test]
fn files_read_a_directory_or_nothing() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("a.toml"), "a").unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();

    let got = files(dir.path()).unwrap();

    assert_eq!(got.len(), 1);
    assert_eq!(got["a.toml"], "a");
    assert_eq!(files(&dir.path().join("none")), Ok(BTreeMap::new()));
    let err = files(&dir.path().join("a.toml")).unwrap_err();
    assert!(err.starts_with("read "), "{err}");
}

#[test]
fn a_planned_component_round_trips_through_json() {
    let planned = Planned::new("lang-rust".to_owned(), "instructions changed".to_owned());

    let text = serde_json::to_string(&planned).unwrap();

    assert_eq!(
        text,
        "{\"component\":\"lang-rust\",\"reason\":\"instructions changed\"}"
    );
    assert_eq!(serde_json::from_str::<Planned>(&text).unwrap(), planned);
}

/// An agent file with `own` text and an included section `file` whose
/// expanded body is `body`.
fn with_sections(own: &str, sections: &[(&str, &str)]) -> String {
    let mut text = format!("{own}\n");
    for (file, body) in sections {
        text.push_str(&format!(
            "<?include\nfile: ../../docs/agents/{file}\n?>\n{body}\n<?/include?>\n"
        ));
    }
    text
}

/// A tree whose agents `a`, `b` and `c` include section `s`, and `d`
/// includes `s` and `t`, with `body` as the expanded text of `s`.
fn shared_tree(root: &Path, own_b: &str, body: &str) {
    let write = |name: &str, text: String| {
        let path = root.join(format!(".claude/agents/{name}.md"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("lang-a", with_sections("own a", &[("s.md", body)]));
    write("lang-b", with_sections(own_b, &[("s.md", body)]));
    write("lang-c", with_sections("own c", &[("s.md", body)]));
    write(
        "lang-d",
        with_sections("own d", &[("s.md", body), ("t.md", "t body")]),
    );
    let docs = root.join("docs/srs");
    fs::create_dir_all(&docs).unwrap();
    fs::create_dir_all(root.join("docs/domain-model")).unwrap();
    fs::write(root.join("docs/domain-model/index.md"), "# hub\n").unwrap();
    fs::write(docs.join("06-security.md"), "# 6\n").unwrap();
}

#[test]
fn a_shared_section_change_plans_one_component_per_set_of_sections() {
    let (base, head) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    shared_tree(base.path(), "own b", "s v1");
    shared_tree(head.path(), "own b", "s v2");

    let got = between(base.path(), head.path()).unwrap();

    assert_eq!(
        got,
        vec![
            Planned::new(
                "lang-a".to_owned(),
                "shared sections changed; also covers lang-b, lang-c".to_owned()
            ),
            Planned::new("lang-d".to_owned(), "shared sections changed".to_owned()),
        ]
    );
}

#[test]
fn a_shared_section_change_plans_one_component_per_set_and_model() {
    let (base, head) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    for (root, body) in [(base.path(), "s v1"), (head.path(), "s v2")] {
        shared_tree(root, "own b", body);
        // lang-c reads the same sections as lang-a and lang-b on a model
        // of its own.
        let c = format!(
            "---\nmodel: haiku\n---\n{}",
            with_sections("own c", &[("s.md", body)])
        );
        fs::write(root.join(".claude/agents/lang-c.md"), c).unwrap();
    }

    let got = between(base.path(), head.path()).unwrap();

    assert_eq!(
        got,
        vec![
            Planned::new(
                "lang-a".to_owned(),
                "shared sections changed; also covers lang-b".to_owned()
            ),
            Planned::new("lang-c".to_owned(), "shared sections changed".to_owned()),
            Planned::new("lang-d".to_owned(), "shared sections changed".to_owned()),
        ]
    );
}

#[test]
fn a_component_whose_own_text_changed_is_always_planned() {
    let (base, head) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    shared_tree(base.path(), "own b", "s v1");
    shared_tree(head.path(), "own b changed", "s v2");

    let got = between(base.path(), head.path()).unwrap();

    let names: Vec<(&str, &str)> = got
        .iter()
        .map(|p| (p.component.as_str(), p.reason.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("lang-a", "shared sections changed; also covers lang-c"),
            ("lang-b", "instructions changed"),
            ("lang-d", "shared sections changed"),
        ]
    );
}

#[test]
fn strip_includes_drops_only_the_expanded_bodies() {
    let text = with_sections("own", &[("s.md", "body one\nbody two")]);

    let got = strip_includes(&text);

    assert_eq!(
        got,
        "own\n<?include\nfile: ../../docs/agents/s.md\n?>\n<?/include?>\n"
    );
    assert_eq!(strip_includes("no sections\n"), "no sections\n");
}

#[test]
fn sections_of_names_each_included_file_once_sorted() {
    let text = with_sections("own", &[("t.md", "x"), ("s.md", "y"), ("t.md", "z")]);

    assert_eq!(
        sections_of(&text),
        ["../../docs/agents/s.md", "../../docs/agents/t.md"]
    );
    assert!(sections_of("none\n").is_empty());
}

#[test]
fn estimate_scales_with_cases_and_shrinks_with_parallelism() {
    // The last full evaluation: 230 cases took 475 runs, 21 s and about
    // 4 cents a run.
    let got = estimate(100, 12);

    assert_eq!(
        got,
        Estimate {
            runs: 210,
            minutes: 7,
            cents: 840,
        }
    );
    assert!(estimate(100, 4).minutes > got.minutes);
    assert_eq!(estimate(0, 12).runs, 0);
    // No bound counts as one at a time: 3 runs of 21 s.
    assert_eq!(estimate(1, 0).minutes, 2);
}

#[test]
fn an_estimate_reads_as_one_line() {
    assert_eq!(
        estimate(100, 12).to_string(),
        "about 210 runs, about 7 min, about $8.40"
    );
}

/// Two trees for the consent tests: main's, whose CODEOWNERS assigns
/// the cases, and a pull request's that changes one case of
/// `lang-rust`, adds one and a note beside them, removes the only case
/// of `review-code`, and brings the component `lang-toml` with a case.
fn consent_trees() -> (TempDir, TempDir) {
    let (base, head) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    tree(base.path());
    tree(head.path());
    let write = |root: &Path, rel: &str, body: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    write(
        base.path(),
        ".github/CODEOWNERS",
        "# the stakeholder\n/tooling/review-eval/cases/ @owner\n",
    );
    let cases = "tooling/review-eval/cases";
    write(
        head.path(),
        &format!("{cases}/lang-rust/unwrap.toml"),
        "v2\n",
    );
    write(
        head.path(),
        &format!("{cases}/lang-rust/added.toml"),
        "new\n",
    );
    write(
        head.path(),
        &format!("{cases}/lang-rust/notes.md"),
        "a note\n",
    );
    fs::remove_file(head.path().join(format!("{cases}/review-code/keeps.toml"))).unwrap();
    write(head.path(), ".claude/agents/lang-toml.md", "toml v1\n");
    write(
        head.path(),
        &format!("{cases}/lang-toml/table.toml"),
        "new\n",
    );

    (base, head)
}

#[test]
fn consented_sorts_each_changed_case_file_by_the_stakeholder_s_consent() {
    let (base, head) = consent_trees();
    let planned = between(base.path(), head.path()).unwrap();
    let consents = [
        "looks right".to_owned(),
        "I consent to `tooling/review-eval/cases/lang-rust/unwrap.toml` \
         and to tooling/review-eval/cases/review-code/."
            .to_owned(),
    ];

    let got = consented(base.path(), head.path(), planned, &consents).unwrap();

    let sorted: Vec<(&str, &[String], &[String])> = got
        .iter()
        .map(|p| (p.component.as_str(), &p.consented[..], &p.unconsented[..]))
        .collect();
    let (unwrap, added, keeps) = (
        "unwrap.toml".to_owned(),
        "added.toml".to_owned(),
        "keeps.toml".to_owned(),
    );
    assert_eq!(
        sorted,
        [
            // A changed case the comment names; an added one it does not.
            ("lang-rust", &[unwrap][..], &[added][..]),
            // A component main holds no case for is judged by its own.
            ("lang-toml", &[][..], &[][..]),
            // A removed case, named through its directory; the deep
            // instance runs the same suite.
            ("review-code", &[keeps.clone()][..], &[][..]),
            ("review-code-deep", &[keeps][..], &[][..]),
        ]
    );
}

#[test]
fn consented_takes_no_comment_for_no_consent() {
    let (base, head) = consent_trees();
    let planned = between(base.path(), head.path()).unwrap();

    let got = consented(base.path(), head.path(), planned, &[]).unwrap();

    assert!(got.iter().all(|p| p.consented.is_empty()), "{got:?}");
    assert_eq!(got[0].unconsented, ["added.toml", "unwrap.toml"]);
}

#[test]
fn consented_reads_main_s_codeowners_or_none() {
    let (base, head) = consent_trees();
    let planned = between(base.path(), head.path()).unwrap();
    // A pattern names what it owns only while main's CODEOWNERS assigns
    // it; the pull request's CODEOWNERS is not read.
    fs::write(base.path().join(CODEOWNERS), "unwrap.toml @owner\n").unwrap();
    fs::create_dir_all(head.path().join(".github")).unwrap();
    fs::write(head.path().join(CODEOWNERS), "added.toml @owner\n").unwrap();
    let by_patterns = ["consenting to unwrap.toml and added.toml".to_owned()];

    let got = consented(base.path(), head.path(), planned.clone(), &by_patterns).unwrap();
    assert_eq!(got[0].consented, ["unwrap.toml"]);
    assert_eq!(got[0].unconsented, ["added.toml"]);

    // A tree without CODEOWNERS assigns nothing; a path named in full
    // still names itself.
    fs::remove_file(base.path().join(CODEOWNERS)).unwrap();
    let in_full = ["tooling/review-eval/cases/lang-rust/added.toml is fine".to_owned()];
    let got = consented(base.path(), head.path(), planned.clone(), &in_full).unwrap();
    assert_eq!(got[0].consented, ["added.toml"]);

    // One that does not read fails the plan.
    fs::create_dir_all(base.path().join(CODEOWNERS)).unwrap();
    let err = consented(base.path(), head.path(), planned, &in_full).unwrap_err();
    assert!(err.starts_with("read "), "{err}");
    assert!(err.contains("CODEOWNERS"), "{err}");
}

#[test]
fn a_planned_component_carries_its_sorted_case_files_through_json() {
    let planned = Planned {
        consented: vec!["a.toml".to_owned()],
        unconsented: vec!["b.toml".to_owned()],
        ..Planned::new("lang-rust".to_owned(), "cases changed".to_owned())
    };

    let text = serde_json::to_string(&planned).unwrap();

    assert_eq!(
        text,
        "{\"component\":\"lang-rust\",\"reason\":\"cases changed\",\
         \"consented\":[\"a.toml\"],\"unconsented\":[\"b.toml\"]}"
    );
    assert_eq!(serde_json::from_str::<Planned>(&text).unwrap(), planned);
}

#[test]
fn consented_fails_on_a_case_directory_that_does_not_read() {
    let (base, head) = consent_trees();
    let planned = between(base.path(), head.path()).unwrap();
    // Main's directory of lang-rust's cases is a file: its case files
    // cannot be compared, and the plan fails rather than sort none.
    let dir = base.path().join("tooling/review-eval/cases/lang-rust");
    fs::remove_dir_all(&dir).unwrap();
    fs::write(&dir, "no directory").unwrap();

    let err = consented(base.path(), head.path(), planned, &[]).unwrap_err();

    assert!(err.starts_with("read "), "{err}");
    assert!(err.contains("lang-rust"), "{err}");
}

#[test]
fn a_planned_component_says_which_version_of_its_sorted_case_files_judges() {
    let planned = Planned::new("lang-rust".to_owned(), "cases changed".to_owned());
    // No case file sorted, no line.
    assert_eq!(planned.judged(), Vec::<String>::new());
    let theirs = Planned {
        consented: vec!["a.toml".to_owned(), "b.toml".to_owned()],
        ..planned.clone()
    };
    assert_eq!(
        theirs.judged(),
        ["the pull request's version judges, a stakeholder comment names it: a.toml, b.toml"]
    );
    let both = Planned {
        unconsented: vec!["c.toml".to_owned()],
        ..theirs
    };
    assert_eq!(
        both.judged(),
        [
            "the pull request's version judges, a stakeholder comment names it: a.toml, b.toml",
            "main's version judges, no stakeholder comment names it: c.toml",
        ]
    );
}

#[test]
fn a_changed_skill_plans_every_component_that_names_it() {
    let (base, head) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let naming = "---\nskills: checks\n---\nrust v1\n";
    for root in [base.path(), head.path()] {
        tree(root);
        fs::write(root.join(".claude/agents/lang-rust.md"), naming).unwrap();
        fs::write(root.join(".claude/agents/review-code.md"), naming).unwrap();
        fs::create_dir_all(root.join(".claude/skills/checks")).unwrap();
        fs::write(root.join(".claude/skills/checks/SKILL.md"), "v1\n").unwrap();
    }
    assert!(between(base.path(), head.path()).unwrap().is_empty());
    fs::write(head.path().join(".claude/skills/checks/SKILL.md"), "v2\n").unwrap();
    fs::write(head.path().join(".claude/skills/review/SKILL.md"), "v2\n").unwrap();

    let got = between(base.path(), head.path()).unwrap();

    let names: Vec<(&str, &str)> = got
        .iter()
        .map(|p| (p.component.as_str(), p.reason.as_str()))
        .collect();
    // The deep instance includes nothing of the skill: it names none.
    assert_eq!(
        names,
        [
            ("lang-rust", "a skill it names changed"),
            ("review-code", "a skill it names changed"),
        ]
    );
}
