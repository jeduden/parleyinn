//! What the record binds a result `make` signs to: its tree, another
//! commit's, or none (REC-27, ENG-42).

use super::*;

#[test]
fn a_result_live_ingest_recorded_with_its_worktree_matches_is_bound_to_its_tree() {
    let w = World::recorded_by(Some(TREE), 2, true);
    let key = w.p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&w.p.parinn_home().join("store.db")).unwrap();
    let origins: Vec<_> = administration::origin::derive(&store, &key)
        .unwrap()
        .into_values()
        .collect();
    assert!(
        !origins.contains(&administration::origin::Origin::Ingested),
        "no ingest seat: {origins:?}"
    );
    drop(store);

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let results = &json(&receipt)["body"]["results"];
    assert_eq!(results[0]["evidence_class"], "own check", "{receipt}");
    assert_eq!(results[0]["tree"], TREE);
    assert!(!err.contains("unbound"), "{err}");
}

#[test]
fn a_result_bound_to_another_tree_is_no_result_of_this_commit() {
    let w = World::bound(&TREE.replace('2', "3"));

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(json(&receipt)["body"]["results"], serde_json::json!([]));
    assert!(!err.contains("unbound"), "it is no claim either: {err}");
}
