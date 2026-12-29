use std::fs;
use std::path::{Path, PathBuf};

use administration::node::Node;
use audit::entry::{BACKUP, Entry};
use serde_json::{Value, json};

use super::*;
use crate::tests::{DEV, Process, audited, junk_store, set_mode};
use crate::{EXIT_FAILURE, EXIT_INTEGRITY, EXIT_OK};

/// What `args` print in `p`'s home, where they have to succeed.
fn ran(p: &Process, args: &[&str]) -> String {
    let (code, out, err) = p.invoke(args, &DEV);
    assert_eq!(code, EXIT_OK, "{args:?}: {err}");

    out
}

/// Backs up `p`'s home into `name` beside it.
fn backed_up(p: &Process, name: &str) -> PathBuf {
    let dir = p.dir.path().join(name);
    ran(p, &["backup", "create", dir.to_str().unwrap()]);

    fs::canonicalize(dir).unwrap()
}

/// The transcript a [`node`] ingested.
const LINES: &str = "one\ntwo\nthree\n";

/// A node that ingested three lines and pinned a constraint and a fact.
fn node() -> Process {
    let p = Process::new();
    ran(&p, &["ingest", "--path", &p.transcript(LINES)]);
    ran(&p, &["risk-acceptance", "record"]);
    ran(&p, &["pin", "add", "Never push to main."]);
    ran(&p, &["pin", "add", "--type", "fact", "It is slow."]);

    p
}

/// Another node, and a copy of its home, moved nowhere.
fn other() -> (Process, PathBuf) {
    let p = node();
    let copy = backed_up(&p, "copy");

    (p, copy)
}

/// `parinn backup restore` of `copy` in `p`'s home, with `more` flags.
fn from(p: &Process, copy: &Path, more: &[&str]) -> (u8, String, String) {
    let mut args = vec!["backup", "restore", copy.to_str().unwrap()];
    args.extend(more);

    p.invoke(&args, &DEV)
}

/// Every event the store in `dir` holds: its address, what it is chained
/// by, its content and its transcript timestamp.
fn events(dir: &Path) -> Vec<(String, String, Option<Value>, Option<String>)> {
    let store = Store::open_read_only(&dir.join("store.db")).unwrap();
    let writers = store.seats().unwrap().into_iter().map(|s| s.writer);

    writers
        .flat_map(|writer| store.log(writer).unwrap())
        .map(|e| {
            let (address, hash) = (e.link.header.address, e.link.hash);
            (
                address.to_string(),
                hash.to_string(),
                e.content,
                e.transcript_timestamp,
            )
        })
        .collect()
}

/// The range each writer of the store in `dir` holds.
fn ranges(dir: &Path) -> Vec<String> {
    let store = Store::open_read_only(&dir.join("store.db")).unwrap();
    let logs = store.seats().unwrap().into_iter().map(|s| {
        let held = store.log(s.writer).unwrap().len();
        format!("{}:1-{held}", s.writer)
    });

    logs.collect()
}

/// `p`'s node and its store.
fn opened(p: &Process) -> (Store, Node) {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();

    (store, node)
}

/// The details of the entries `counter` counted in `p`'s audit log.
fn counted(p: &Process, counter: &str) -> Vec<String> {
    let entries = audited(p).into_iter();

    entries
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| {
            assert_eq!(e.operation, OP);
            e.detail
        })
        .collect()
}

/// The backups `p`'s audit log says one started at or from.
fn started(p: &Process) -> Vec<String> {
    let entries = audited(p);

    entries
        .iter()
        .filter_map(Entry::started_backup)
        .map(str::to_owned)
        .collect()
}

/// Changes the store at `dir`, its search index attached as `idx`, with
/// `sql`.
fn alter(dir: &Path, sql: &str) {
    let db = rusqlite::Connection::open(dir.join("store.db")).unwrap();
    let index = dir.join(store::search_index::FILE);
    db.execute("ATTACH DATABASE ?1 AS idx", [index.to_str().unwrap()])
        .unwrap();
    db.execute_batch(sql).unwrap();
}

/// Asserts that `p`'s home passes `parinn verify`.
fn verifies(p: &Process) {
    let (code, _, err) = p.invoke(&["verify"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
}

fn object(line: &str) -> Value {
    serde_json::from_str(line).unwrap()
}

#[test]
fn a_preview_says_what_a_copy_would_bring_and_changes_nothing() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let (before, log) = (events(&p.parinn_home()), audited(&p));

    let (code, out, err) = from(&p, &copy, &[]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let lines: Vec<&str> = out.lines().collect();
    let (there, ranges) = (events(&copy), ranges(&copy));
    let first = format!(
        "a backup restore from {} would reinstate {} events of 2 writers, ",
        copy.display(),
        there.len()
    );
    assert!(lines[0].starts_with(&first), "{out}");
    assert_eq!(ranges.len(), 2);
    for range in &ranges {
        assert!(lines[0].contains(range), "{out}");
    }
    let pin = there.iter().find(|(_, _, content, _)| {
        let text = content.as_ref().and_then(|c| c["text"].as_str());
        text == Some("Never push to main.")
    });
    assert_eq!(
        lines[1..],
        [
            "pins of the copy that will not restore to any agent here:",
            &format!("  {} v1 constraint 1: Never push to main.", pin.unwrap().0),
            "while a backup restore runs, this home takes no other write: other parinn processes \
             wait for theirs, or fail it",
            "pass --yes to make this backup restore",
        ]
    );
    assert_eq!(events(&p.parinn_home()), before);
    assert_eq!(audited(&p), log);
}

#[test]
fn a_preview_as_json_says_the_same() {
    let (other, copy) = other();
    let p = Process::new();

    let (code, out, err) = from(&p, &copy, &["--json"]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let said = object(&out);
    assert_eq!(said["backup"], copy.to_str().unwrap());
    assert_eq!(said["made"], false);
    let taken = &said["reinstates"];
    assert_eq!(taken["events"], events(&copy).len());
    assert_eq!((&taken["writers"], &taken["seats"]), (&json!(2), &json!(2)));
    let room = opened(&other).1.personal_room().to_string();
    assert_eq!(taken["rooms"], json!([room]));
    assert_eq!(said["already_held"], 0);
    assert_eq!(said["first_refused_segments"], json!([]));
    assert_eq!(said["pins_not_restoring"][0]["text"], "Never push to main.");
    assert_eq!(said["index_checked"], true);
}

#[test]
fn a_copy_of_the_home_itself_holds_nothing_to_reinstate() {
    let p = node();
    let copy = backed_up(&p, "copy");
    let log = audited(&p);

    let (code, out, err) = from(&p, &copy, &[]);
    let confirmed = from(&p, &copy, &["--yes"]);
    let (as_json, object_said, _) = from(&p, &copy, &["--yes", "--json"]);

    assert_eq!((code, as_json, err.as_str()), (EXIT_OK, EXIT_OK, ""));
    assert_eq!(confirmed, (EXIT_OK, out.clone(), String::new()));
    assert_eq!(
        out,
        format!(
            "this node holds every event of the copy at {} already, and content purged here \
             stays purged: there is nothing to reinstate\n",
            copy.display()
        )
    );
    let said = object(&object_said);
    assert_eq!(said["already_held"], events(&copy).len());
    let taken = &said["reinstates"]["events"];
    assert_eq!((taken, &said["made"]), (&json!(0), &json!(false)));
    assert_eq!(audited(&p), log);
}

#[test]
fn without_a_terminal_it_is_refused_before_anything() {
    let mut p = Process::new();
    p.terminal = false;

    let (code, out, err) = from(&p, Path::new("/nowhere"), &[]);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("a principal act needs a terminal"), "{err}");
    assert_eq!(counted(&p, "principal_act_refused").len(), 1);
    assert!(!p.parinn_home().join("store.db").exists());
}

/// OWN-22: a widening act waits for the risk acceptance a run leaves open.
#[test]
fn a_run_that_leaves_a_residual_risk_open_refuses_it() {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["ingest", "--path", &p.transcript("mine\n")]);
    let before = events(&p.parinn_home());

    for (refusals, more) in [(1, &[][..]), (2, &["--yes"])] {
        let (code, out, err) = from(&p, &copy, more);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
        assert!(err.contains("residual risks are open"), "{err}");
        assert_eq!(counted(&p, "principal_act_refused").len(), refusals);
        assert!(counted(&p, "backup_restore_failed").is_empty());
        assert_eq!(events(&p.parinn_home()), before);
        assert!(started(&p).is_empty());
    }
}

#[test]
fn a_home_that_does_not_open_is_said() {
    let p = Process::new();
    p.configure("");
    junk_store(&p);

    let (code, _, err) = from(&p, Path::new("/nowhere"), &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.starts_with("parinn backup restore: the store"), "{err}");
}

/// SEC-31: a purge names the copy by its path.
#[test]
fn a_copy_whose_path_the_audit_log_cannot_hold_is_refused() {
    let (other, copy) = other();
    let p = Process::new();
    let secret = format!("ghp_{}", "a1B2c3D4e5".repeat(4));

    for name in [secret.as_str(), "two\nlines"] {
        let moved = other.dir.path().join(name);
        fs::rename(&copy, &moved).unwrap();
        let (code, _, err) = from(&p, &moved, &[]);
        fs::rename(&moved, &copy).unwrap();

        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert!(err.contains("a purge could not name the copy"), "{err}");
    }

    let why = "the audit log cannot hold the copy's path as it is";
    assert_eq!(counted(&p, "backup_restore_failed"), [why; 2]);
    assert!(audited(&p).iter().all(|e| !e.detail.contains(&secret)));
}

#[test]
fn unknown_redaction_patterns_refuse_it() {
    let (_other, copy) = other();
    let p = Process::new();
    p.configure("not toml [");

    let (code, _, err) = from(&p, &copy, &[]);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("redaction patterns are unknown"), "{err}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["the redaction patterns are unknown"]
    );
}

#[test]
fn a_directory_that_holds_no_store_or_is_not_there_is_named() {
    let p = Process::new();
    let empty = fs::canonicalize(p.dir.path()).unwrap().join("empty");
    fs::create_dir(&empty).unwrap();

    let (no_store, _, first) = from(&p, &empty, &[]);
    let (missing, _, second) = from(&p, &empty.join("gone"), &[]);

    assert_eq!((no_store, missing), (EXIT_FAILURE, EXIT_FAILURE));
    assert_eq!(
        first,
        format!(
            "parinn backup restore: no store at {}/store.db: name a directory parinn backup \
             create wrote\n",
            empty.display()
        )
    );
    let unread = format!("read the directory {}/gone: ", empty.display());
    assert!(second.contains(&unread), "{second}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["the directory holds no store", "the copy could not be read"]
    );
}

#[test]
fn a_store_that_does_not_open_as_a_copy_is_counted() {
    let (_other, copy) = other();
    let p = Process::new();

    alter(
        &copy,
        "UPDATE meta SET value = '0' WHERE key = 'schema_version'",
    );
    let (older, _, first) = from(&p, &copy, &[]);
    set_mode(&copy.join("store.db"), 0o644);
    let (loose, _, second) = from(&p, &copy, &[]);

    assert_eq!((older, loose), (EXIT_INTEGRITY, EXIT_FAILURE));
    assert!(first.contains("is schema version 0, older than"), "{first}");
    assert!(second.contains("fix its permissions to 600"), "{second}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["the copy's store is refused", "the copy could not be read"]
    );
    assert_eq!(counted(&p, "store_format_refused").len(), 1);
}

/// What a copy changed by `sql` is refused for, and that this home holds
/// nothing of it.
fn unverified(sql: &str) -> String {
    let (_other, copy) = other();
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let before = events(&p.parinn_home());
    alter(&copy, sql);

    let (code, out, err) = from(&p, &copy, &[]);

    assert_eq!((code, out.as_str()), (EXIT_INTEGRITY, ""), "{err}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["the copy does not pass verify"]
    );
    assert_eq!(events(&p.parinn_home()), before);

    err
}

#[test]
fn a_copy_that_does_not_pass_verify_is_refused_whole() {
    let content = unverified("UPDATE events SET content = '{}' WHERE seq = 2");
    let index = unverified("DELETE FROM idx.search_writers");
    let object = unverified("CREATE VIEW \"x\u{1b}[2J\" AS SELECT 1");

    let refused = "the copy does not pass verify, so nothing of it is reinstated: ";
    for (err, why) in [
        (&content, "does not open its commitment"),
        (&index, "run parinn rebuild where the copy was taken"),
        (&object, "x<U+001B>[2J"),
    ] {
        assert!(err.contains(refused) && err.contains(why), "{err}");
    }
}

#[test]
fn a_copy_whose_audit_log_does_not_check_is_refused() {
    let (_other, copy) = other();
    let p = Process::new();
    let log = copy.join("audit/audit-000001.jsonl");
    let text = fs::read_to_string(&log).unwrap();

    fs::write(&log, text.replacen("\"entry\":1", "\"entry\":7", 1)).unwrap();
    let (broken, _, first) = from(&p, &copy, &[]);
    fs::remove_dir_all(copy.join("audit")).unwrap();
    let (none, _, second) = from(&p, &copy, &[]);
    fs::write(copy.join("audit"), "no directory").unwrap();
    let (unread, _, third) = from(&p, &copy, &[]);

    assert_eq!(
        (broken, none, unread),
        (EXIT_INTEGRITY, EXIT_INTEGRITY, EXIT_FAILURE)
    );
    assert!(first.contains("audit log does not pass verify"), "{first}");
    assert!(second.contains("audit log holds no entry"), "{second}");
    assert!(third.contains("read the copy's audit log: "), "{third}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        [
            "the copy does not pass verify",
            "the copy does not pass verify",
            "the copy could not be read"
        ]
    );
}

/// ENG-03: the check of the copy's search index stops as verify's does.
#[test]
fn a_copy_whose_index_is_not_derived_in_time_is_said_to_be_unchecked() {
    let (_other, copy) = other();
    let mut p = Process::new();
    p.clock_step = 100;

    let (code, out, err) = from(&p, &copy, &[]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.contains("the copy's search index is unchecked"),
        "{out}"
    );
    assert_eq!(counted(&p, "verify_timed_out").len(), 1);
}

/// SEC-12: a quarantine in force in the copy refuses it whole.
#[test]
fn each_cause_that_refuses_it_whole_is_named_and_counted_by_its_key() {
    let from_home = node();
    for run in ["r-1", "r-2"] {
        ran(&from_home, &["quarantine", "add", "--run", run]);
    }
    let copy = backed_up(&from_home, "copy");
    let p = Process::new();
    ran(&p, &["pin", "add", "Kept here."]);
    let before = events(&p.parinn_home());

    let (code, out, err) = from(&p, &copy, &["--json"]);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    let acts: Vec<String> = events(&copy)
        .into_iter()
        .filter(|(_, _, content, _)| {
            content
                .as_ref()
                .is_some_and(|c| c["act"] == "quarantine_add")
        })
        .map(|(address, ..)| address)
        .collect();
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!((acts.len(), lines.len()), (2, 3), "{err}");
    assert_eq!(
        lines[0],
        "parinn backup restore: refused, and nothing is reinstated:"
    );
    for (act, line) in acts.iter().zip(&lines[1..]) {
        assert!(line.starts_with("  the copy holds a quarantine"), "{err}");
        assert!(line.contains(&format!("added at {act}, ")), "{err}");
    }
    let detail = "refused: a quarantine in force in the copy is not held here";
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        [
            format!("{detail} {}", acts[0]),
            format!("{detail} {}", acts[1])
        ]
    );
    assert_eq!(events(&p.parinn_home()), before);
    assert!(started(&p).is_empty());
}

/// A stdout that closes once `takes` more texts were flushed through it.
struct Closing {
    takes: usize,
}

impl std::io::Write for Closing {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        if self.takes == 0 {
            return Err(std::io::Error::other("closed"));
        }

        Ok(text.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.takes = self.takes.saturating_sub(1);

        Ok(())
    }
}

/// Runs a backup restore of `copy` in `p`'s home with a stdout that
/// closes once it `takes` that many texts.
fn unwritten(p: &Process, copy: &Path, takes: usize, more: &[&str]) -> (u8, String) {
    let args = ["backup", "restore", copy.to_str().unwrap()];
    let args = args.iter().chain(more).map(|a| (*a).to_owned());
    let (mut out, mut err) = (Closing { takes }, Vec::new());
    let code = p.with_context(&DEV, |ctx| crate::run(args, ctx, &mut out, &mut err));

    (code, String::from_utf8(err).unwrap())
}

#[test]
fn a_preview_that_cannot_be_written_fails_and_is_counted() {
    let (_other, copy) = other();
    let p = Process::new();

    let (code, err) = unwritten(&p, &copy, 0, &[]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("the output cannot be written"), "{err}");
    assert_eq!(
        counted(&p, "backup_restore_failed"),
        ["what the backup restore does could not be written"]
    );
    assert!(audited(&p).iter().all(|e| e.kind != BACKUP));
}

mod confirmed;
mod refused_segments;
