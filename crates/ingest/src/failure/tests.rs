use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;

use key::KeyError;
use store::StoreError;

use crate::IngestError;

fn store_failed() -> IngestError {
    IngestError::Store(StoreError::Overtaken)
}

fn unreported() -> IngestError {
    IngestError::Unreported(Box::new(store_failed()))
}

/// I6, SEC-31: each failure has a cause of its own, and none holds what
/// the failure itself says, which may name a path.
#[test]
fn each_failure_has_a_cause_of_its_own_that_names_no_path() {
    let path = || PathBuf::from("/secret/path");
    let failed = || io::Error::other("/secret/path");
    let failures = [
        IngestError::Read {
            path: path(),
            source: failed(),
        },
        IngestError::NotUtf8(path()),
        IngestError::Empty(path()),
        IngestError::Spool(failed()),
        IngestError::Changed { path: path() },
        IngestError::Gone {
            path: path(),
            source: failed(),
        },
        IngestError::Waits {
            name: "/secret/path".to_owned(),
        },
        IngestError::Key(KeyError::Entropy("/secret/path".to_owned())),
        IngestError::Admin(administration::AdminError::NoHome),
        store_failed(),
        unreported(),
        IngestError::DeadlinePassed,
    ];

    let causes: BTreeSet<&str> = failures.iter().map(IngestError::cause).collect();

    assert_eq!(causes.len(), failures.len(), "{causes:?}");
    assert!(!causes.iter().any(|c| c.contains("secret")), "{causes:?}");
}

/// I6: a failure to read back what was recorded is told apart from any
/// other failure of the store beside it.
#[test]
fn the_causes_of_one_ingest_name_what_stopped_it_and_each_failure_beside_it() {
    let report = crate::report::tests::report(1, "a", Vec::new());
    let said = format!("read back the runs recorded: {}", store_failed());
    assert_eq!(unreported().to_string(), said);
    let read_back = unreported().cause();
    assert!(read_back.contains("read back"), "{read_back}");
    let stopped = IngestError::Partial {
        report: Box::new(report),
        lines: 1,
        source: Box::new(IngestError::NotUtf8(PathBuf::new())),
        other_failures: vec![store_failed(), unreported()],
    };

    assert_eq!(
        stopped.causes(),
        [
            "a transcript is not UTF-8",
            "the store failed as a transcript was ingested",
            read_back
        ]
    );
    assert_eq!(stopped.cause(), "a transcript is not UTF-8");
    assert_eq!(store_failed().causes(), [store_failed().cause()]);
}
