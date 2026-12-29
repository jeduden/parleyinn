use std::path::Path;

use audit::entry::Entry;
use record::digest::RecordDigestError;
use record::id::{Seq, WriterId};
use store::PayloadsLeft;

use super::*;
use crate::EXIT_FAILURE;
use crate::tests::{DEV, Process, audited};

fn full() -> io::Error {
    io::Error::new(io::ErrorKind::StorageFull, "no space left")
}

fn changed() -> Reinstate {
    Reinstate {
        writer: WriterId::derive(&[1; 32]),
        first: Seq::FIRST,
        last: Seq::FIRST,
    }
}

/// What is said of a copy that changed, up to the range that did.
const CHANGED: &str = "the copy changed since this backup restore was planned, so nothing is \
                       reinstated: run parinn backup restore again without --yes to see what the \
                       copy would bring now; it changed in ";

fn broken() -> VerifyError {
    VerifyError::Genesis("no inception")
}

fn unread() -> VerifyError {
    VerifyError::Store(StoreError::PurgePending)
}

/// A failure, its exit code, what the audit log says of it and how it
/// begins to tell the principal.
type Row = (Failure, u8, (Kind, &'static str), &'static str);

/// What verify finds wrong.
fn unverified() -> Vec<Row> {
    let chain = AuditError::Broken {
        file: "2026-01.jsonl".to_owned(),
        line: 1,
        why: "hash does not match",
    };
    let rejected = (Kind::Rejected, "the copy does not pass verify");
    vec![
        (
            Failure::Copy(broken()),
            EXIT_INTEGRITY,
            rejected,
            "the copy does not pass verify, so nothing of it is reinstated: no inception",
        ),
        (
            Failure::Audit(chain),
            EXIT_INTEGRITY,
            rejected,
            "the copy's audit log does not pass verify, so nothing of the copy is reinstated: ",
        ),
        (
            Failure::NoEntry,
            EXIT_INTEGRITY,
            rejected,
            "the copy's audit log holds no entry, and parinn backup create records each backup \
             before it copies: nothing of the copy is reinstated",
        ),
        (
            Failure::Home(broken()),
            EXIT_INTEGRITY,
            (
                Kind::Rejected,
                "the home would not pass verify with the events of the copy in it",
            ),
            "this home would not pass verify with the events of the copy in it, so nothing is \
             reinstated: no inception",
        ),
        (
            Failure::HomeItself(broken()),
            EXIT_INTEGRITY,
            (Kind::Rejected, "the home does not pass verify as it is"),
            "this home does not pass verify as it is, so nothing is reinstated in it: no inception",
        ),
    ]
}

/// A directory that is named wrong.
fn misnamed() -> Vec<Row> {
    vec![
        (
            Failure::Unnameable,
            EXIT_FAILURE,
            (
                Kind::Rejected,
                "the audit log cannot hold the copy's path as it is",
            ),
            "the audit log cannot hold this directory's path as it is, so a purge could not \
             name the copy: move it to another directory",
        ),
        (
            Failure::NoStore("/copy/store.db".into()),
            EXIT_FAILURE,
            (Kind::Rejected, "the directory holds no store"),
            "no store at /copy/store.db: name a directory parinn backup create wrote",
        ),
    ]
}

/// A copy that cannot be read.
fn unreadable() -> Vec<Row> {
    let unread_copy = (Kind::Failed, "the copy could not be read");
    let directory = Failure::Unreadable {
        dir: "/copy".into(),
        source: full(),
    };
    let busy = AuditError::Busy { path: "a".into() };
    vec![
        (
            directory,
            EXIT_FAILURE,
            unread_copy,
            "read the directory /copy: no space left",
        ),
        (
            Failure::Opened(StoreError::NoIndex),
            EXIT_FAILURE,
            unread_copy,
            "open the copy's store: ",
        ),
        (
            Failure::Copy(unread()),
            EXIT_FAILURE,
            unread_copy,
            "read the copy: a purge is pending",
        ),
        (
            Failure::Audit(busy),
            EXIT_FAILURE,
            unread_copy,
            "read the copy's audit log: ",
        ),
    ]
}

/// What failed here.
fn failed_here() -> Vec<Row> {
    let stopped = (Kind::Failed, "the copy could not be reinstated");
    vec![
        (
            Failure::Patterns("the patterns are unknown".to_owned()),
            EXIT_FAILURE,
            (Kind::Failed, "the redaction patterns are unknown"),
            "the patterns are unknown: nothing is reinstated",
        ),
        (
            Failure::Stopped(StoreError::PurgePending.into()),
            EXIT_FAILURE,
            stopped,
            "nothing is reinstated: a purge is pending",
        ),
        (
            Failure::Unsaid(full()),
            EXIT_FAILURE,
            (
                Kind::Failed,
                "what the backup restore does could not be written",
            ),
            "the output cannot be written, so nothing is reinstated: no space left",
        ),
        (
            Failure::Unrecorded("full".into()),
            EXIT_FAILURE,
            (Kind::Failed, "the audit log took no entry for its start"),
            "the audit log took no entry for the backup restore, so nothing is reinstated: full",
        ),
        (
            Failure::NotMade(StoreError::PurgePending.into()),
            EXIT_FAILURE,
            stopped,
            "the backup restore could not be made: a purge is pending: run parinn rebuild to \
             finish it; run parinn backup restore \
             again, which shows what of the copy this node still lacks",
        ),
        (
            Failure::CopyChanged(changed()),
            EXIT_FAILURE,
            (Kind::Rejected, "the copy changed since it was planned"),
            CHANGED,
        ),
        (
            Failure::RefusedSince(Vec::new()),
            EXIT_FAILURE,
            (Kind::Rejected, "refused since it was planned"),
            "refused since it was planned, and nothing is reinstated",
        ),
    ]
}

fn table() -> impl Iterator<Item = Row> {
    let tables = [unverified(), misnamed(), unreadable(), failed_here()];

    tables.into_iter().flatten()
}

#[test]
fn each_failure_has_its_exit_code_its_entry_and_its_words() {
    for (failure, code, counted, said) in table() {
        assert_eq!(failure.code(), code, "{failure:?}");
        assert_eq!(failure.counted(), counted, "{failure:?}");
        assert!(
            failure.to_string().starts_with(said),
            "{failure:?}: {failure}"
        );
    }
}

#[test]
fn a_failure_keeps_its_cause() {
    for (failure, ..) in table() {
        let caused = !matches!(
            failure,
            Failure::Patterns(_)
                | Failure::Unnameable
                | Failure::NoStore(_)
                | Failure::NoEntry
                | Failure::CopyChanged(_)
                | Failure::RefusedSince(_)
        );

        assert_eq!(failure.source().is_some(), caused, "{failure:?}");
    }
    assert!(matches!(Failure::from(broken()), Failure::Copy(_)));
    let busy = AuditError::Busy { path: "a".into() };
    assert!(matches!(Failure::from(busy), Failure::Audit(_)));
    let failed = AdminError::from(StoreError::PurgePending);
    assert!(matches!(Failure::from(failed), Failure::Stopped(_)));
}

/// ADM-06: each thing that stops a backup restore under way is said in its
/// own words, and only a home that would not pass verify is read again.
#[test]
fn what_stopped_it_is_told_apart() {
    let unasked = || panic!("the home is not verified again");
    let causes = vec![Refusal::OtherSeat {
        writer: changed().writer,
    }];

    let refused = Failure::of(Stopped::Refused(causes.clone()), unasked);
    let copy_changed = Failure::of(Stopped::CopyChanged(changed()), unasked);
    let failed = Failure::of(Stopped::Failed(StoreError::NoIndex.into()), unasked);
    let unverified = |own| Failure::of(Stopped::Unverified(broken()), || own);

    assert!(matches!(refused, Failure::RefusedSince(found) if found == causes));
    assert!(matches!(copy_changed, Failure::CopyChanged(range) if range == changed()));
    assert!(matches!(
        failed,
        Failure::NotMade(AdminError::Store(StoreError::NoIndex))
    ));
    assert!(matches!(unverified(None), Failure::Home(_)));
    assert!(matches!(unverified(Some(broken())), Failure::HomeItself(_)));
}

/// A backup restore rolled back that left the payloads `names`.
fn left(names: &[String]) -> NotCarriedOut {
    NotCarriedOut {
        why: Stopped::CopyChanged(changed()),
        payloads_left: Some(Box::new(PayloadsLeft {
            payloads: names.to_vec(),
            why: StoreError::Io(full()),
        })),
    }
}

/// I6: what a rolled back backup restore could not remove is content of the
/// copy in this home, each named to the principal and in the audit log.
#[test]
fn payloads_left_in_the_home_are_said_and_counted_by_name() {
    let names = ["ab", "cd"].map(|n| n.repeat(32));
    let (p, mut err) = (Process::new(), Vec::new());

    let why = p.with_context(&DEV, |ctx| {
        Failure::not_carried_out(ctx, Path::new("/home/x"), left(&names), || None, &mut err)
    });

    assert!(matches!(why, Failure::CopyChanged(_)));
    assert_eq!(
        String::from_utf8(err).unwrap(),
        format!(
            "parinn backup restore: 2 payloads in /home/x/payloads hold content of the copy, as \
             they could not be removed (the store file: no space left): make this backup \
             restore again, which takes them in, or move them out of there and delete them once \
             parinn verify passes:\n  {}\n  {}\n",
            names[0], names[1]
        )
    );
    let counted: Vec<_> = audited(&p)
        .into_iter()
        .map(|e| (e.kind, e.counter.unwrap(), e.detail))
        .collect();
    let entry = |name: &String| {
        (
            "failed".to_owned(),
            "backup_restore_failed".to_owned(),
            format!("content of the copy stays in this home in payload {name}"),
        )
    };
    assert_eq!(counted, names.iter().map(entry).collect::<Vec<_>>());
}

/// I6: causes that came up since the plan are named and counted one by one,
/// as those the plan finds are.
#[test]
fn causes_since_the_plan_are_each_named_and_counted() {
    let writer = changed().writer;
    let causes = vec![
        Refusal::OtherSeat { writer },
        Refusal::SharedIndexSlot {
            writer,
            with: writer,
        },
    ];
    let details = causes
        .iter()
        .map(|c| format!("{} {writer}", c.detail()))
        .collect::<Vec<_>>();
    let texts = causes
        .iter()
        .map(|c| format!("  {c}\n"))
        .collect::<String>();
    let (p, mut err) = (Process::new(), Vec::new());

    let why = Failure::RefusedSince(causes);
    let code = p.with_context(&DEV, |ctx| report(ctx, &why, &mut err));

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        String::from_utf8(err).unwrap(),
        format!(
            "parinn backup restore: refused since it was planned, and nothing is \
             reinstated:\n{texts}"
        )
    );
    let entries = audited(&p);
    let found: Vec<_> = entries.iter().map(|e| e.detail.clone()).collect();
    assert_eq!(found, details);
    let counter = |e: &Entry| e.counter.as_deref() == Some("backup_restore_failed");
    assert!(entries.iter().all(counter));
}

/// The copy is not blamed for what was wrong in the home before it. A home
/// that could not be read again says nothing of what it holds.
#[test]
fn a_home_that_fails_verify_by_itself_is_told_from_one_the_copy_would_break() {
    let own = VerifyError::Genesis("two inceptions");
    let of_home = |own| Failure::of_home(broken(), own);

    assert!(matches!(
        of_home(Some(own)),
        Failure::HomeItself(VerifyError::Genesis("two inceptions"))
    ));
    for own in [None, Some(unread())] {
        assert!(matches!(
            of_home(own),
            Failure::Home(VerifyError::Genesis("no inception"))
        ));
    }
}

/// What reporting `failure` counts, and what it says on stderr.
fn reported(failure: &Failure) -> (Vec<String>, String) {
    let (p, mut err) = (Process::new(), Vec::new());
    let code = p.with_context(&DEV, |ctx| report(ctx, failure, &mut err));
    assert_eq!(code, failure.code());
    let counters = audited(&p).into_iter().filter_map(|e| e.counter);

    (counters.collect(), String::from_utf8(err).unwrap())
}

/// ADM-05: a copy of another version is refused as a home's store is, and
/// no one is told to move their own home aside for it.
#[test]
fn a_store_of_another_version_is_refused_in_words_about_the_copy() {
    let newer = Failure::Opened(StoreError::Newer { found: 99 });
    let older = Failure::Opened(StoreError::Older { found: 0 });
    let format = Failure::Opened(StoreError::Format {
        key: "record_hash".to_owned(),
        found: "md5\u{1b}".to_owned(),
    });

    for failure in [&newer, &older, &format] {
        let (counters, said) = reported(failure);

        assert_eq!(failure.code(), EXIT_INTEGRITY, "{failure}");
        assert_eq!(counters, ["backup_restore_failed", "store_format_refused"]);
        assert!(!said.contains("home"), "{said}");
    }
    assert!(
        newer
            .to_string()
            .ends_with("schema version 99, newer than this parinn's 1"),
        "{newer}"
    );
    assert_eq!(
        older.to_string(),
        "the copy's store is schema version 0, older than this parinn's 1, and no store is \
         migrated before 1.0.0"
    );
    assert_eq!(
        format.to_string(),
        "the copy's store records record_hash \"md5\\u{1b}\", which this parinn does not write"
    );
}

/// REC-31, ADR-2612061900: what verify refuses of a home it refuses of a
/// copy, counted under the same counter.
#[test]
fn a_digest_or_signature_algorithm_of_the_copy_is_counted_as_refused() {
    let digest = VerifyError::Digest {
        address: None,
        reason: "a digest of an unknown hash".to_owned(),
    };
    let algorithm = VerifyError::Algorithm {
        class: "seat",
        at: "w".to_owned(),
        source: key::KeyError::UnknownAlgorithm("rot13".to_owned()),
    };
    let opened = Failure::Opened(StoreError::Digest {
        address: None,
        error: Box::new(RecordDigestError::Untagged),
    });

    let counters = |failure: &Failure| reported(failure).0;

    assert_eq!(opened.code(), EXIT_INTEGRITY);
    for refused in [Failure::Copy(digest), opened] {
        assert_eq!(
            counters(&refused),
            ["backup_restore_failed", "digest_refused"]
        );
    }
    assert_eq!(
        counters(&Failure::Copy(algorithm)),
        ["backup_restore_failed", "algorithm_refused"]
    );
    assert_eq!(
        counters(&Failure::Copy(broken())),
        ["backup_restore_failed"]
    );
}

/// The advice of verify is for the home the copy was taken of: a rebuild
/// here changes nothing in the copy.
#[test]
fn a_derived_artifact_of_the_copy_is_rebuilt_where_it_was_taken() {
    let writer = store::WriterId::derive(&[1; 32]);
    let worktree = "w".to_owned();
    let reason = "differs";

    for e in [
        VerifyError::Derived { writer },
        VerifyError::DerivedWorktree { worktree },
        VerifyError::Index { reason },
    ] {
        let said = Failure::Copy(e).to_string();

        assert!(
            said.ends_with(
                "run parinn rebuild where the copy was taken, then take a new backup there"
            ),
            "{said}"
        );
    }
}

/// SEC-06: what verify says of a copy may hold its text.
#[test]
fn a_failure_is_said_with_nothing_a_terminal_would_act_on() {
    let hostile = VerifyError::Unshipped {
        objects: vec!["trigger x\u{1b}[2J\n\u{202e}y".to_owned()],
    };

    let (_, said) = reported(&Failure::Copy(hostile));

    assert_eq!(
        said,
        "parinn backup restore: the copy does not pass verify, so nothing of it is reinstated: \
         the store holds schema objects this parinn does not ship: \
         trigger x<U+001B>[2J<U+000A><U+202E>y\n"
    );
}

/// A process whose home has no directory to keep an audit log in.
fn without_an_audit_log() -> Process {
    let p = Process::new();
    p.configure("");
    let audit = p.parinn_home().join("audit");
    std::fs::write(&audit, "no directory").unwrap();
    crate::tests::set_mode(&audit, 0o600);

    p
}

#[test]
fn one_payload_left_is_said_as_one() {
    let (p, mut err) = (Process::new(), Vec::new());

    p.with_context(&DEV, |ctx| {
        let e = left(&["ab".repeat(32)]);
        Failure::not_carried_out(ctx, Path::new("/home/x"), e, || None, &mut err)
    });

    let err = String::from_utf8(err).unwrap();
    assert!(
        err.starts_with(
            "parinn backup restore: 1 payload in /home/x/payloads holds content of the copy, as \
             it could not be removed (the store file: no space left): make this backup restore \
             again, which takes it in, or move it out of there and delete it once parinn verify \
             passes:\n"
        ),
        "{err}"
    );
}

/// I6: a payload left in the home that the audit log takes no entry for is
/// said twice over.
#[test]
fn a_payload_left_that_the_audit_log_cannot_take_is_said() {
    let (p, mut err) = (without_an_audit_log(), Vec::new());
    let name = "ab".repeat(32);

    p.with_context(&DEV, |ctx| {
        let e = left(std::slice::from_ref(&name));
        Failure::not_carried_out(ctx, Path::new("/home/x"), e, || None, &mut err)
    });

    let err = String::from_utf8(err).unwrap();
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!((lines.len(), lines[1]), (3, &*format!("  {name}")), "{err}");
    assert!(
        lines[2].starts_with("parinn backup restore: audit the failure: "),
        "{err}"
    );
}

/// I6: a failure the audit log takes no entry for is said twice over.
#[test]
fn a_failure_the_audit_log_cannot_take_is_said() {
    let (p, mut err) = (without_an_audit_log(), Vec::new());

    let code = p.with_context(&DEV, |ctx| report(ctx, &Failure::NoEntry, &mut err));

    let err = String::from_utf8(err).unwrap();
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!((code, lines.len()), (EXIT_INTEGRITY, 2), "{err}");
    assert!(
        lines[0].starts_with("parinn backup restore: audit the failure: "),
        "{err}"
    );
    assert!(lines[1].contains("holds no entry"), "{err}");
}
