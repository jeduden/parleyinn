use serde_json::{Value, json};

use super::*;
use crate::purge::tests::residue::with_residue;
use crate::purge::tests::{journalling, open, with_a_run};
use crate::tests::DEV;
use crate::{EXIT_FAILURE, EXIT_OK};

#[test]
fn a_store_that_never_purged_has_nothing_left() {
    let (p, _) = with_a_run();

    let left = left(&open(&p).1).unwrap();

    assert_eq!(left, Left::default());
    assert_eq!(left.findings(), Vec::<String>::new());
}

#[test]
fn doctor_fails_on_a_pending_purge_naming_its_residue_whatever_was_acknowledged() {
    let (p, path) = with_residue();
    let residue = left(&open(&p).1).unwrap().residue;
    assert_eq!(residue.len(), 2, "{residue:?}");
    assert!(residue[0].starts_with("the payload of "), "{residue:?}");
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);

    let (code, _, err) = p.invoke(&["doctor"], &DEV);
    let (json_code, json, _) = p.invoke(&["doctor", "--json"], &DEV);

    assert_eq!((code, json_code), (EXIT_FAILURE, EXIT_FAILURE));
    let said = format!(
        "parinn doctor: a purge is pending; {FINISHES}; not cleared: {}\n",
        residue.join(", ")
    );
    assert_eq!(err, said);
    let shown: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(shown["purge_residue"], json!(residue));
    assert_eq!(shown["transcript_source_unaudited"], false);
    std::fs::remove_dir_all(path).unwrap();
    assert_eq!(p.invoke(&["rebuild"], &DEV).0, EXIT_OK);
    p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_OK, "it finished");
}

#[test]
fn doctor_fails_while_the_audit_log_lacks_a_source_a_purge_could_not_confirm() {
    let (p, _) = with_a_run();
    drop(journalling(&p, "('unconfirmed', '1')"));
    p.invoke(&["counter", "ack"], &DEV);

    let (code, json, err) = p.invoke(&["doctor", "--json"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("could not recompute a transcript source's consumed-prefix hash"),
        "{err}"
    );
    let shown: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(shown["purge_residue"], json!([]));
    assert_eq!(shown["transcript_source_unaudited"], true);
}

#[test]
fn doctor_fails_on_a_purge_journal_it_cannot_read() {
    let (p, _) = with_a_run();
    drop(journalling(&p, "('unconfirmed', 'three')"));

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("count of unconfirmed sources"), "{err}");
}
