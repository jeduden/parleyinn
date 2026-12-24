use super::*;
use crate::tests::{DEV, Process, audited, owner_only_dirs, set_mode};
use record::digest::RecordDigestError;

/// A command that only reads the store.
const SHOW: &str = "repository show";

/// A refusal of each kind.
fn refusals() -> [StoreError; 3] {
    [
        StoreError::Newer { found: 2 },
        StoreError::Older { found: 0 },
        StoreError::Format {
            key: "header_encoding".to_owned(),
            found: "other".to_owned(),
        },
    ]
}

/// A failure to read a store, which refuses none.
fn corrupt() -> StoreError {
    StoreError::Corrupt {
        address: None,
        what: "no schema version".to_owned(),
    }
}

/// The kind, counter, operation and detail of an audit entry.
type Entry = (String, String, String, String);

fn entry(kind: &str, counter: &str, operation: &str, detail: &str) -> Entry {
    [kind, counter, operation, detail].map(str::to_owned).into()
}

/// Each audit entry of `p`.
fn entries(p: &Process) -> Vec<Entry> {
    audited(p)
        .into_iter()
        .map(|e| (e.kind, e.counter.unwrap_or_default(), e.operation, e.detail))
        .collect()
}

/// What a command that only reads the store and a node's start say of `e`.
fn said_of(p: &Process, e: &StoreError) -> [String; 2] {
    p.with_context(&DEV, |ctx| {
        [failure_text(ctx, SHOW, e), start_failure_text(ctx, e)]
    })
}

#[test]
fn a_store_of_another_version_or_format_is_refused_and_one_that_does_not_read_is_not() {
    assert!(refusals().iter().all(is_refusal));
    assert!(!is_refusal(&corrupt()));
}

#[test]
fn each_refusal_is_said_audited_and_counted_under_its_operation() {
    let p = Process::new();

    for e in refusals() {
        assert_eq!(said_of(&p, &e), [e.to_string(), e.to_string()]);
    }

    let detail = "the store's schema version or format is not one this parinn opens";
    let refused = [SHOW, "start"].map(|by| entry("rejected", "store_format_refused", by, detail));
    assert_eq!(entries(&p), vec![refused; 3].concat());
}

#[test]
fn a_digest_of_a_hash_the_store_does_not_record_is_refused_under_its_own_counter() {
    let p = Process::new();
    let e = StoreError::Digest {
        address: None,
        error: Box::new(RecordDigestError::UnknownHash),
    };

    assert_eq!(said_of(&p, &e), [e.to_string(), e.to_string()]);

    let detail = "a stored digest of the record is of a hash the store does not record";
    let refused = [SHOW, "start"].map(|by| entry("rejected", "digest_refused", by, detail));
    assert_eq!(entries(&p), refused);
}

#[test]
fn a_start_over_a_store_that_does_not_read_is_said_and_audited_as_failed() {
    let p = Process::new();

    let said = p.with_context(&DEV, |ctx| start_failure_text(ctx, &corrupt()));

    assert_eq!(said, corrupt().to_string());
    let detail = "the node could not start";
    let failed = entry("failed", "node_start_failed", "start", detail);
    assert_eq!(entries(&p), [failed]);
}

/// It starts no node, so none failed to start. Its caller says so, not the
/// name of its operation.
#[test]
fn a_command_that_only_reads_the_store_counts_no_failed_start() {
    let p = Process::new();

    for operation in [SHOW, "start"] {
        let said = p.with_context(&DEV, |ctx| failure_text(ctx, operation, &corrupt()));
        assert_eq!(said, corrupt().to_string());
    }

    assert_eq!(entries(&p), []);
}

#[test]
fn what_the_audit_log_cannot_take_says_so() {
    let p = Process::new();
    owner_only_dirs(&p.parinn_home());
    let audit = p.parinn_home().join("audit");
    std::fs::write(&audit, "").unwrap();
    set_mode(&audit, 0o600);
    let refusal = StoreError::Older { found: 0 };

    let [read, start] = said_of(&p, &refusal);
    let failed = p.with_context(&DEV, |ctx| start_failure_text(ctx, &corrupt()));

    for (said, unaudited) in [
        (read, format!("{refusal}; audit the refusal: ")),
        (start, format!("{refusal}; audit the refusal: ")),
        (failed, format!("{}; audit the node's start: ", corrupt())),
    ] {
        assert!(said.starts_with(&unaudited), "{said}");
    }
}
