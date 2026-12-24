use super::*;
use crate::tests::{DEV, Process, audited, owner_only_dirs, set_mode};
use record::digest::RecordDigestError;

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

/// The kind, counter, operation and detail of each audit entry of `p`.
fn entries(p: &Process) -> Vec<(String, String, String, String)> {
    audited(p)
        .into_iter()
        .map(|e| (e.kind, e.counter.unwrap_or_default(), e.operation, e.detail))
        .collect()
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
        assert_eq!(
            p.with_context(&DEV, |ctx| failure_text(ctx, "start", &e)),
            e.to_string()
        );
    }

    let entry = [
        "rejected",
        "store_format_refused",
        "start",
        "the store's schema version or format is not one this parinn opens",
    ]
    .map(str::to_owned);
    assert_eq!(entries(&p), vec![entry.into(); 3]);
}

#[test]
fn a_digest_of_a_hash_the_store_does_not_record_is_refused_under_its_own_counter() {
    let p = Process::new();
    let e = StoreError::Digest {
        address: None,
        error: Box::new(RecordDigestError::UnknownHash),
    };

    let said = p.with_context(&DEV, |ctx| failure_text(ctx, "start", &e));

    assert_eq!(said, e.to_string());
    let entry = [
        "rejected",
        "digest_refused",
        "start",
        "a stored digest of the record is of a hash the store does not record",
    ]
    .map(str::to_owned);
    assert_eq!(entries(&p), [entry.into()]);
}

#[test]
fn a_store_that_does_not_read_is_said_and_audited_by_none() {
    let p = Process::new();

    let said = p.with_context(&DEV, |ctx| failure_text(ctx, "start", &corrupt()));

    assert_eq!(said, corrupt().to_string());
    assert_eq!(audited(&p), []);
}

#[test]
fn a_refusal_the_audit_log_cannot_take_says_so() {
    let p = Process::new();
    owner_only_dirs(&p.parinn_home());
    let audit = p.parinn_home().join("audit");
    std::fs::write(&audit, "").unwrap();
    set_mode(&audit, 0o600);
    let refusal = StoreError::Older { found: 0 };

    let said = p.with_context(&DEV, |ctx| failure_text(ctx, "start", &refusal));

    assert!(
        said.starts_with(&format!("{refusal}; audit the refusal: ")),
        "{said}"
    );
}
