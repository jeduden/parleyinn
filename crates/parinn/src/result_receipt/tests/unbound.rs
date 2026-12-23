//! `make`'s report of each result it signs unbound (REC-27, ENG-42).

use super::*;

#[test]
fn make_names_each_unbound_check_with_why_never_its_command_and_counts_it() {
    let w = World::new();

    let (code, _, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let checks = w.checks();
    let list = ListOfChecks::parse(LIST.as_bytes()).unwrap();
    let planner = Planner::new(SCRIPT, &checks, PROGRAM, None).unwrap();
    let why = worktree_matches::Unbound::NoMatch.detail();
    for (i, name) in ["fmt", "lint"].into_iter().enumerate() {
        let line = format!(
            "parinn result-receipt make: unbound {name}: {why}; \
             parinn result-receipt plan gives its command\n"
        );
        assert!(err.contains(&line), "{err}");
        let command = planner.command(&list.checks[i]).unwrap();
        assert!(
            !err.contains(&command),
            "repository text stays off stderr: {err}"
        );
    }
    assert_eq!(
        counted(&w.p, "result_receipt_unbound"),
        [format!("{why} fmt"), format!("{why} lint")],
        "each keyed by its check"
    );
}

#[test]
fn a_tool_call_of_another_run_leaves_every_result_unbound_and_names_that_run() {
    let w = World::bound(TREE);
    let (_, _, err) = w.make(&[]);
    assert!(!err.contains("unbound"), "{err}");
    let lines: String = bash(7, "ls", false)
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = crate::tests::transcript_in(&w.p, "p", "u.jsonl", lines.as_bytes());
    let (code, _, err) =
        w.p.invoke(&["ingest", "--path", &path.display().to_string()], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let store = Store::open_read_only(&w.p.parinn_home().join("store.db")).unwrap();
    let u = store
        .ingested_runs()
        .unwrap()
        .into_iter()
        .find(|r| r.path.ends_with("u.jsonl"))
        .unwrap()
        .writer;
    drop(store);

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_fresh_unbound_claims(&json(&receipt)["body"]["results"], &[true, false]);
    let other = worktree_matches::Unbound::AnotherRun { run: u };
    let why = format!("{} ({})", other.detail(), other.names().unwrap());
    assert!(why.ends_with(&format!("(run {u})")), "{why}");
    assert!(err.contains(&format!("unbound fmt: {why}; ")), "{err}");
    assert!(err.contains(&format!("unbound lint: {why}; ")), "{err}");
    assert_eq!(
        counted(&w.p, "result_receipt_unbound"),
        [
            format!("{} fmt", other.detail()),
            format!("{} lint", other.detail())
        ]
    );
}

#[test]
fn after_a_node_identity_change_a_replaced_key_s_runs_answer_no_check() {
    let mut w = World::new();
    let (code, before, err) = w.make(&[]);
    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(
        json(&before)["body"]["results"].as_array().map(Vec::len),
        Some(2)
    );
    let id = w.p.dir.path().join("machine-id");
    std::fs::write(&id, "moved").unwrap();
    w.p.node_identity = Some(id);

    let (code, after, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let results = json(&after)["body"]["results"].clone();
    assert_eq!(results, serde_json::json!([]), "{err}");
    let why = "its run was recorded under a replaced device key, so it answers no check";
    for name in ["fmt", "lint"] {
        let line = format!("parinn result-receipt make: no result {name}: {why}; ");
        assert!(err.contains(&line), "{err}");
    }
    assert_eq!(
        counted(&w.p, "result_receipt_record_unread"),
        [format!("{why} fmt"), format!("{why} lint")]
    );
}
