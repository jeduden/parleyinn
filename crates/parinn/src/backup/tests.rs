use std::fs;

use administration::node::Node;
use audit::entry::{BACKUP, Entry};
use audit::log::Log;
use record::event::{EventKind, Provenance};
use record::id::WriterId;
use serde_json::Value;

use super::*;
use crate::tests::{DEV, Process, audit_text, audited, break_audit_chain, junk_store};

/// A process whose home holds a record: a node with one pin.
fn recorded() -> Process {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["pin", "add", "--type", "fact", "kept"], &DEV);
    assert_eq!(code, 0, "{err}");
    p
}

/// The details of the entries counted as a failed backup.
fn failures(p: &Process) -> Vec<String> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("backup_failed"))
        .map(|e| e.detail)
        .collect()
}

fn target(p: &Process) -> PathBuf {
    p.dir.path().join("copy")
}

fn create_in(p: &Process, dir: &Path, more: &[&str]) -> (u8, String, String) {
    let mut args = vec!["backup", "create", dir.to_str().unwrap()];
    args.extend(more);
    p.invoke(&args, &DEV)
}

fn words(line: &str) -> impl Iterator<Item = String> + '_ {
    line.split_whitespace().map(str::to_owned)
}

#[test]
fn the_command_line_names_what_to_do_and_one_directory() {
    let asked = |yes, as_json| Asked {
        dir: PathBuf::from("/b"),
        yes,
        as_json,
    };
    for (line, verb, asked) in [
        ("create /b", Verb::BackupCreate, asked(false, false)),
        ("create /b --json", Verb::BackupCreate, asked(false, true)),
        ("restore /b", Verb::BackupRestore, asked(false, false)),
        ("restore /b --yes", Verb::BackupRestore, asked(true, false)),
        (
            "restore --json --yes /b",
            Verb::BackupRestore,
            asked(true, true),
        ),
    ] {
        assert_eq!(parse(words(line)), Ok((verb, asked)), "{line}");
    }
    for (line, why) in [
        ("", "want create DIR or restore DIR"),
        (
            "show /b",
            "unknown subcommand \"show\"; want create DIR or restore DIR",
        ),
        ("create", "want create DIR"),
        ("restore --yes", "want restore DIR"),
        ("create /b /c", "unexpected \"/c\""),
        ("restore /b /c", "unexpected \"/c\""),
        ("create --keys /b", "unknown flag \"--keys\""),
        ("restore --force /b", "unknown flag \"--force\""),
        ("create /b --yes", "unknown flag \"--yes\""),
    ] {
        assert_eq!(parse(words(line)).unwrap_err(), why, "{line}");
    }
}

#[test]
fn a_wrong_command_line_is_a_usage_error() {
    let p = Process::new();

    let (code, _, err) = p.invoke(&["backup", "restore"], &DEV);

    assert_eq!(code, EXIT_USAGE);
    assert_eq!(err, "parinn backup: want restore DIR\n");
    assert!(!p.parinn_home().exists());
}

#[test]
fn a_backup_is_written_checked_and_named_in_the_audit_log() {
    let p = recorded();

    let (code, out, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, 0, "{err}");
    let dest = fs::canonicalize(target(&p)).unwrap();
    assert!(
        out.ends_with(&format!(" to {}, checked\n", dest.display())),
        "{out}"
    );
    let last = audited(&p).pop().unwrap();
    assert_eq!((last.kind.as_str(), last.counter), (BACKUP, None));
    assert_eq!(last.detail, format!("backup started at {}", dest.display()));
    assert!(Log::new(dest.join("audit")).verify().is_ok());
}

#[test]
fn a_backup_says_what_it_holds_as_json() {
    let p = recorded();

    let (code, out, err) = create_in(&p, &target(&p), &["--json"]);

    assert_eq!(code, 0, "{err}");
    let said: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(said["writers"], 1);
    assert!(said["events"].as_u64().unwrap() > 0);
    assert!(said["backup"].as_str().unwrap().ends_with("copy"));
    assert_eq!(said["index_checked"], true);
}

/// The store of `p`'s home and the writer of its device seat.
fn device(p: &Process) -> (Store, WriterId) {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let writer = Node::find(&home, &store).unwrap().device_writer();

    (store, writer)
}

/// The events of `kind` in `p`'s device seat, each address with its
/// provenance and content.
fn held(p: &Process, kind: EventKind) -> Vec<(String, Provenance, Value)> {
    let (store, writer) = device(p);
    let log = store.log(writer).unwrap().into_iter();

    log.filter(|e| e.link.header.kind == kind)
        .map(|e| {
            let header = e.link.header;
            let content = e.content.unwrap();
            (header.address.to_string(), header.provenance, content)
        })
        .collect()
}

/// PRV-01, ADM-06: the event is recorded once the copy is written, so the
/// copy holds none, and it never says where the copy is. It is no principal
/// act, so an open residual risk does not stop it (OWN-22).
#[test]
fn a_backup_is_recorded_as_a_structural_event_and_no_principal_act() {
    let p = recorded();
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("one\ntwo\n")], &DEV);
    assert_eq!(code, 0, "{err}");
    let acts = held(&p, EventKind::PrincipalAct);

    let (code, out, err) = create_in(&p, &target(&p), &["--json"]);

    assert_eq!((code, err.as_str()), (0, ""));
    let said: Value = serde_json::from_str(&out).unwrap();
    let recorded = held(&p, EventKind::Backup);
    let content = json!({"writers": said["writers"], "events": said["events"]});
    let at = said["backup_event"].as_str().unwrap().to_owned();
    assert_eq!(recorded, [(at, Provenance::Structural, content)]);
    assert_eq!(said["writers"], 2);
    assert_eq!(held(&p, EventKind::PrincipalAct), acts);
    let (store, writer) = device(&p);
    let copy = Store::open_read_only(&target(&p).join("store.db")).unwrap();
    let (there, here) = (copy.log(writer).unwrap(), store.log(writer).unwrap());
    assert_eq!(there, here[..here.len() - 1]);
    assert_eq!(p.invoke(&["verify"], &DEV).0, 0);
}

/// I6: the backup stands, and what is not recorded is said and counted.
#[test]
fn a_backup_whose_event_cannot_be_recorded_is_kept_said_and_counted() {
    let p = recorded();
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    fs::write(home.staged(), "no staged start").unwrap();
    #[cfg(unix)]
    crate::tests::set_mode(&home.staged(), 0o600);

    let (code, out, err) = create_in(&p, &target(&p), &["--json"]);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    let said: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(said["backup_event"], Value::Null);
    let dest = fs::canonicalize(target(&p)).unwrap();
    let why = format!(
        "parinn backup create: the copy at {} was written, but its backup event could not be \
         recorded: ",
        dest.display()
    );
    assert!(err.starts_with(&why), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    assert_eq!(failures(&p), [NO_EVENT]);
    assert!(held(&p, EventKind::Backup).is_empty());
    assert!(audited(&p).iter().all(|e| e.removed_backup().is_none()));
}

/// REC-24: the home of a node clone holds the first node's device seat, in
/// which only the first may record, so its backup starts it as a node.
#[test]
fn a_node_clone_records_its_backup_in_a_device_seat_of_its_own() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    p.invoke(&["pin", "add", "kept"], &DEV);
    let (store, first) = device(&p);
    let log = store.log(first).unwrap();
    drop(store);
    fs::write(&id, "second").unwrap();

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!((code, err.as_str()), (0, ""));
    let (store, second) = device(&p);
    assert_ne!(second, first);
    assert_eq!(store.log(first).unwrap(), log);
    assert_eq!(held(&p, EventKind::Backup).len(), 1);
    assert_eq!(p.invoke(&["verify"], &DEV).0, 0);
}

/// SEC-06: a path may hold what reorders or hides text, so each text shows
/// it by its code point and the JSON as an escape of the same path.
#[test]
fn no_text_shows_a_destination_with_what_a_terminal_would_act_on() {
    let p = recorded();
    let dir = p.dir.path().join("\u{202e}ypoc\u{e0041}");
    let shown = "<U+202E>ypoc<U+E0041>";

    let (_, made, _) = create_in(&p, &dir, &[]);
    let (_, _, taken) = create_in(&p, &dir, &[]);
    fs::remove_dir_all(&dir).unwrap();
    let (_, as_json, _) = create_in(&p, &dir, &["--json"]);
    fs::remove_dir_all(&dir).unwrap();
    let mut left = Vec::new();
    remove(&dir, &mut left);
    let why = Failure::Patterns(dir.display().to_string());
    p.with_context(&DEV, |ctx| undone(ctx, &dir, None, &why, &mut left));
    let db = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    db.execute("UPDATE events SET content = '{}' WHERE seq = 1", [])
        .unwrap();
    let (_, _, broken) = create_in(&p, &dir, &[]);

    let left = String::from_utf8(left).unwrap();
    for (text, times) in [(&made, 1), (&taken, 1), (&left, 3), (&broken, 2)] {
        assert_eq!(text.matches(shown).count(), times, "{text}");
        assert!(!text.contains(['\u{202e}', '\u{e0041}']), "{text}");
    }
    assert!(as_json.is_ascii(), "{as_json}");
    let said: Value = serde_json::from_str(&as_json).unwrap();
    assert!(
        said["backup"]
            .as_str()
            .unwrap()
            .ends_with("\u{202e}ypoc\u{e0041}")
    );
}

/// The detail of a backup whose event could not be recorded.
const NO_EVENT: &str = "the backup event could not be recorded";

/// ENG-03: a copy's search index is derived again for no longer than
/// `parinn verify` derives the home's.
#[test]
fn a_backup_whose_index_is_not_derived_in_time_says_so_and_counts_it() {
    let mut p = recorded();
    p.clock_step = 100;

    let (code, out, err) = create_in(&p, &target(&p), &[]);
    let (_, as_json, _) = create_in(&p, &p.dir.path().join("second"), &["--json"]);

    assert_eq!(code, 0, "{err}");
    let but = ", checked but for its search index, which was not derived again in time\n";
    assert!(out.ends_with(but), "{out}");
    let said: Value = serde_json::from_str(&as_json).unwrap();
    assert_eq!(said["index_checked"], false);
    let unchecked: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("verify_timed_out"))
        .map(|e| e.operation)
        .collect();
    assert_eq!(unchecked, [OP; 2]);
    assert!(failures(&p).is_empty());
}

#[test]
fn a_path_the_audit_log_cannot_hold_as_it_is_is_refused_and_not_recorded() {
    let p = recorded();
    let secret = format!("ghp_{}", "a1B2c3D4e5".repeat(4));

    for name in [secret.as_str(), "two\nlines"] {
        let (code, _, err) = create_in(&p, &p.dir.path().join(name), &[]);

        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert!(err.contains("a purge could not name the backup"), "{err}");
        assert!(!p.dir.path().join(name).exists());
    }

    assert_eq!(failures(&p), ["the backup could not be written"; 2]);
    let kept = audited(&p);
    assert!(kept.iter().all(|e| e.kind != BACKUP), "{kept:?}");
    assert!(kept.iter().all(|e| !e.detail.contains(&secret)));
}

#[test]
fn a_home_that_is_not_there_has_nothing_to_back_up_and_is_not_made() {
    let p = Process::new();

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("no store at"), "{err}");
    assert!(!target(&p).exists());
    assert!(!p.parinn_home().exists());
}

/// SEC-02: a home others can read is refused, its audit log with it.
#[cfg(unix)]
#[test]
fn a_home_that_is_refused_is_said_and_nothing_is_written_in_it() {
    let p = recorded();
    let before = audited(&p);
    crate::tests::set_mode(&p.parinn_home(), 0o755);

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("the home wants owner-only permissions"),
        "{err}"
    );
    assert_eq!(err.lines().count(), 1, "{err}");
    assert_eq!(audited(&p), before);
    assert!(!target(&p).exists());
}

/// Takes the store and what goes with it out of `p`'s home.
fn empty(p: &Process) {
    for name in [
        "store.db",
        "store.db-wal",
        "store.db-shm",
        "search_index",
        "keys",
    ] {
        let path = p.parinn_home().join(name);
        if path.is_dir() {
            fs::remove_dir_all(&path).unwrap();
        } else if path.exists() {
            fs::remove_file(&path).unwrap();
        }
    }
}

#[test]
fn a_home_with_no_record_has_nothing_to_back_up_which_is_counted() {
    let p = recorded();
    empty(&p);

    let (no_store, _, first) = create_in(&p, &target(&p), &[]);
    Store::open(&p.parinn_home().join("store.db")).unwrap();
    let (no_record, _, second) = create_in(&p, &target(&p), &[]);

    assert_eq!((no_store, no_record), (EXIT_FAILURE, EXIT_FAILURE));
    assert!(first.contains("no store at"), "{first}");
    assert!(second.contains("holds no record yet"), "{second}");
    assert_eq!(failures(&p), ["there is no record to back up"; 2]);
    assert!(!target(&p).exists());
}

#[test]
fn a_store_that_does_not_open_is_counted_and_nothing_is_written() {
    let p = recorded();
    empty(&p);
    junk_store(&p);

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert_eq!(failures(&p), ["the store could not be opened"]);
    assert!(!target(&p).exists());
}

#[test]
fn a_missing_device_key_is_counted_and_nothing_is_written() {
    let p = recorded();
    fs::remove_dir_all(p.parinn_home().join("keys")).unwrap();

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert_eq!(failures(&p), ["the device key could not be read"]);
    assert!(!target(&p).exists());
}

#[test]
fn a_refused_directory_is_counted_and_left_as_it_is() {
    let p = recorded();
    fs::write(target(&p), "mine").unwrap();

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("exists already"), "{err}");
    assert_eq!(failures(&p), ["the backup's directory was refused"]);
    assert_eq!(fs::read_to_string(target(&p)).unwrap(), "mine");
}

/// Leaves a purge pending in `p`'s store, which fails a copy of it.
fn pend_purge(p: &Process) {
    let db = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS purge_journal (id INTEGER PRIMARY KEY,
             kind TEXT NOT NULL, target TEXT NOT NULL, UNIQUE (kind, target)) STRICT;
         INSERT INTO purge_journal (kind, target) VALUES ('payload', 'x')",
    )
    .unwrap();
}

#[test]
fn a_copy_that_cannot_be_written_is_counted_and_removed() {
    let p = recorded();
    pend_purge(&p);

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("a purge is pending"), "{err}");
    assert_eq!(failures(&p), ["the backup could not be written"]);
    assert!(!target(&p).exists());
}

#[test]
fn a_copy_that_does_not_pass_verify_is_kept_counted_and_exits_3() {
    let p = recorded();
    let db = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    let changed = "UPDATE events SET content = '{}' WHERE content LIKE '%kept%'";
    db.execute(changed, []).unwrap();

    let (code, out, err) = create_in(&p, &target(&p), &[]);

    assert_eq!((code, out.as_str()), (EXIT_INTEGRITY, ""), "{err}");
    assert!(
        err.contains("was written, but does not pass verify"),
        "{err}"
    );
    assert_eq!(failures(&p), ["the backup does not pass verify"]);
    assert!(target(&p).join("store.db").exists());
    assert_eq!(held(&p, EventKind::Backup).len(), 1);
}

/// The check of the copy decides the exit code.
#[test]
fn a_copy_that_does_not_pass_verify_exits_3_though_its_event_is_not_recorded() {
    let p = recorded();
    let db = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    db.execute("UPDATE events SET content = '{}' WHERE seq = 1", [])
        .unwrap();

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    assert_eq!(failures(&p), [NO_EVENT, "the backup does not pass verify"]);
    assert!(target(&p).join("store.db").exists());
}

/// REC-31, I6: the copy is refused under the counters `parinn verify` has.
#[test]
fn a_refused_digest_or_algorithm_of_the_copy_is_counted_as_verify_counts_it() {
    let untagged = "UPDATE events SET hash = replace(hash, 'sha384:', '')
                    WHERE content LIKE '%kept%'";
    let certificate = "UPDATE seats SET certificate = replace(certificate, 'ed25519:', '')
                       WHERE certificate NOT LIKE '%\"device\"%'";
    for (counter, changed) in [
        ("digest_refused", untagged),
        ("algorithm_refused", certificate),
    ] {
        let p = recorded();
        p.invoke(&["ingest", "--path", &p.transcript("one\n")], &DEV);
        let db = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
        assert_eq!(db.execute(changed, []).unwrap(), 1);
        drop(db);

        let (verified, _, _) = p.invoke(&["verify"], &DEV);
        let (code, _, err) = create_in(&p, &target(&p), &[]);

        assert_eq!((verified, code), (EXIT_INTEGRITY, EXIT_INTEGRITY), "{err}");
        let refused: Vec<_> = audited(&p)
            .into_iter()
            .filter(|e| e.counter.as_deref() == Some(counter))
            .map(|e| (e.operation, e.detail))
            .collect();
        let operations: Vec<_> = refused.iter().map(|(by, _)| by.as_str()).collect();
        assert_eq!(operations, ["verify", OP]);
        assert_eq!(refused[0].1, refused[1].1);
        assert!(failures(&p).contains(&"the backup does not pass verify".to_owned()));
    }
}

#[test]
fn a_copy_whose_audit_chain_is_broken_is_kept_counted_and_exits_3() {
    let p = recorded();
    for earlier in ["one", "two"] {
        create_in(&p, &p.dir.path().join(earlier), &[]);
    }
    break_audit_chain(&p);

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    assert!(err.contains("does not pass verify"), "{err}");
    assert!(target(&p).join("store.db").exists());
    let log = audit_text(&p);
    let last = log.lines().last().unwrap();
    assert!(last.contains("the backup does not pass verify"), "{log}");
}

#[test]
fn a_copy_that_was_changed_or_is_missing_does_not_pass() {
    let p = recorded();
    create_in(&p, &target(&p), &[]);
    let db = rusqlite::Connection::open(target(&p).join("store.db")).unwrap();
    db.execute("UPDATE events SET content = '{}' WHERE seq = 1", [])
        .unwrap();
    drop(db);
    let refused = |dir: &Path| {
        p.with_context(&DEV, |ctx| {
            let (_, _, key) = opened(ctx, &mut Vec::new()).unwrap();
            checked(ctx, dir, &key).unwrap_err()
        })
    };

    let changed = refused(&target(&p));
    let missing = refused(&p.dir.path().join("nothing"));

    assert!(
        matches!(&changed, Failure::Verify(e) if e.class() == "content"),
        "{changed}"
    );
    assert!(matches!(missing, Failure::Store(_)), "{missing}");
}

#[test]
fn removing_what_is_not_there_is_said() {
    let dir = testkit::TempDir::new().unwrap();
    let mut err = Vec::new();

    assert!(!remove(&dir.path().join("gone"), &mut err));

    let err = String::from_utf8(err).unwrap();
    assert!(err.starts_with("parinn backup create: remove "), "{err}");
}

/// A purge still has to list a backup that stays where it was.
#[test]
fn a_failed_backup_that_cannot_be_removed_is_not_recorded_as_removed() {
    let p = recorded();
    fs::write(target(&p), "no directory").unwrap();
    let mut err = Vec::new();

    let code = p.with_context(&DEV, |ctx| {
        let why = Failure::Unnameable;
        undone(ctx, &target(&p), Some("/copy"), &why, &mut err)
    });

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(failures(&p), ["the backup could not be written"]);
    let kept = audited(&p);
    assert!(kept.iter().all(|e| e.kind != BACKUP), "{kept:?}");
}

/// SEC-31: a purge names a backup, and the copy of a backup restore, by
/// the path an entry holds.
#[test]
fn the_audit_log_holds_a_path_only_whole_and_as_it_is() {
    let p = recorded();
    let secret = format!("/ghp_{}", "a1B2c3D4e5".repeat(4));
    let held = |path: &str| {
        p.with_context(&DEV, |ctx| {
            holdable_path(ctx, &ctx.home().unwrap(), Path::new(path)).map(|p| p.map(str::to_owned))
        })
    };

    assert_eq!(held("/copy"), Ok(Some("/copy".to_owned())));
    assert_eq!(held("/two\nlines"), Ok(None));
    assert_eq!(held(&secret), Ok(None));
    p.configure("not toml [");
    let unknown = held("/copy").unwrap_err();
    assert!(
        unknown.contains("redaction patterns are unknown"),
        "{unknown}"
    );
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_text_is_refused_and_not_recorded() {
    use std::os::unix::ffi::OsStrExt as _;
    let p = recorded();
    let dest = Path::new(std::ffi::OsStr::from_bytes(b"/copy-\xff"));

    let refused = p.with_context(&DEV, |ctx| {
        noted(ctx, &ctx.home().unwrap(), dest).unwrap_err()
    });

    assert!(matches!(refused, Failure::Unnameable), "{refused}");
    assert!(audited(&p).iter().all(|e| e.kind != BACKUP));
}

#[cfg(unix)]
#[test]
fn a_failure_the_audit_log_cannot_take_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let p = recorded();
    let log = p.parinn_home().join("audit");
    if log.exists() {
        fs::remove_dir_all(&log).unwrap();
    }
    fs::write(&log, "no directory").unwrap();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o600)).unwrap();

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("audit the failure"), "{err}");
    assert!(err.contains("took no entry for the backup"), "{err}");
    assert!(!target(&p).exists());
}

#[test]
fn unknown_redaction_patterns_fail_the_backup_and_record_no_destination() {
    let p = recorded();
    let configuration = p.parinn_home().join("config.toml");
    fs::write(&configuration, "not toml [").unwrap();
    #[cfg(unix)]
    crate::tests::set_mode(&configuration, 0o600);

    let (code, _, err) = create_in(&p, &target(&p), &[]);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("redaction patterns are unknown"), "{err}");
    assert_eq!(failures(&p), ["the backup could not be written"]);
    assert!(audited(&p).iter().all(|e| e.kind != BACKUP));
    assert!(!target(&p).exists());
}

#[test]
fn a_backup_that_fails_after_its_entry_is_recorded_as_removed() {
    let p = recorded();
    pend_purge(&p);

    create_in(&p, &target(&p), &[]);

    let kept = audited(&p);
    let started = kept.iter().filter_map(Entry::started_backup).next();
    assert!(started.unwrap().ends_with("copy"), "{kept:?}");
    assert_eq!(kept.last().unwrap().removed_backup(), started);
}

#[test]
fn a_failure_keeps_its_cause() {
    use std::error::Error as _;

    let failure = Failure::from(store::StoreError::PurgePending);

    assert!(failure.source().is_some());
    assert_eq!(
        failure.to_string(),
        store::StoreError::PurgePending.to_string()
    );
    let audit = Failure::from(audit::AuditError::Busy { path: "a".into() });
    assert!(audit.source().is_some());
    assert_eq!(audit.to_string(), audit.source().unwrap().to_string());
    let verify = Failure::from(VerifyError::from(store::StoreError::PurgePending));
    assert!(verify.source().is_some());
    assert_eq!(verify.to_string(), verify.source().unwrap().to_string());
    let unrecorded = Failure::Unrecorded("full".into());
    assert!(unrecorded.source().is_some());
    assert!(Failure::Patterns("unknown".into()).source().is_none());
    assert!(Failure::Unnameable.source().is_none());
}
