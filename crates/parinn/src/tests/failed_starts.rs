//! The parinn tests of a node that cannot start: whatever starts it says
//! why, logs it, and audits and counts it once (OPS-01, I6).

use super::part4::{audit_text, store_sql};
use super::*;

/// Ingests one line in `p`, which starts its node.
fn ingest(p: &Process) -> (u8, String, String) {
    p.invoke(&["ingest", "--path", &p.transcript(CLEAN_LINE)], &DEV)
}

/// A process whose node started and ingested one line.
fn started() -> Process {
    let p = Process::new();
    let (code, _, err) = ingest(&p);
    assert_eq!(code, EXIT_OK, "{err}");

    p
}

/// The kind, counter and detail of each audit entry a start of `p`'s node
/// left.
fn starts(p: &Process) -> Vec<(String, String, String)> {
    audited(p)
        .into_iter()
        .filter(|e| e.operation == "start")
        .map(|e| (e.kind, e.counter.unwrap_or_default(), e.detail))
        .collect()
}

/// Damages the home of a node that started.
type Damage = fn(&Process);

fn older_store(p: &Process) {
    store_sql(
        p,
        "UPDATE meta SET value = '0' WHERE key = 'schema_version'",
    );
}

fn unknown_digests(p: &Process) {
    store_sql(
        p,
        "UPDATE events SET hash = replace(hash, 'sha384:', 'md5:')",
    );
}

fn no_device_key(p: &Process) {
    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();
}

fn untagged_device_key(p: &Process) {
    let key = p.parinn_home().join("keys/device.key");
    let tagged = std::fs::read_to_string(&key).unwrap();
    std::fs::write(&key, tagged.replace("ed25519:", "")).unwrap();
}

fn unread_seats(p: &Process) {
    store_sql(p, "UPDATE seats SET room = 'no room'");
}

fn no_store(p: &Process) {
    std::fs::remove_file(p.parinn_home().join("store.db")).unwrap();
}

/// Leaves a refused segment whose row the start itself spoils as it
/// records the refusal, so its own look for refused segments then fails.
fn segment_spoilt_meanwhile(p: &Process) {
    store_sql(
        p,
        "UPDATE segments SET format_version = 99 WHERE writer IN
             (SELECT writer FROM events WHERE kind = 'transcript_line');
         CREATE TRIGGER spoil AFTER INSERT ON events WHEN NEW.kind = 'segment_refusal'
         BEGIN UPDATE segments SET format_version = -1 WHERE format_version = 99; END",
    );
}

/// Each damage a start fails for with no counter of its own, and why.
const FAILURES: [(Damage, &str); 4] = [
    (junk_store, "the store: file is not a database"),
    (unread_seats, "the store is corrupt: "),
    (segment_spoilt_meanwhile, "the store is corrupt: "),
    (
        no_store,
        "the home holds a device key but the store no device seat it certified",
    ),
];

/// The one entry of a failed start.
fn failed_start() -> [(String, String, String); 1] {
    let entry = ["failed", "node_start_failed", "the node could not start"];

    [entry.map(str::to_owned).into()]
}

#[test]
fn an_ingest_that_cannot_start_the_node_says_why_and_counts_it_once() {
    for (damage, why) in FAILURES {
        let p = started();
        damage(&p);

        let (code, out, err) = ingest(&p);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
        let said = err.lines().last().unwrap_or_default();
        assert!(said.starts_with(&format!("parinn ingest: {why}")), "{err}");
        assert_eq!(starts(&p), failed_start(), "{err}");
    }
}

/// The MCP server, a recall, a principal act and whatever else starts the
/// node leave one entry each time it cannot start.
#[test]
fn every_command_that_starts_the_node_counts_a_failed_start_once() {
    let commands: [&[&str]; 8] = [
        &["mcp"],
        &["event", "search", "alpha"],
        &["quarantine", "list"],
        &["quarantine", "add", "--run", "r"],
        &["counter", "ack"],
        &["pin", "list"],
        &["repository", "bind"],
        &["uninstall"],
    ];
    for (damage, why) in FAILURES {
        let p = started();
        damage(&p);
        let mut expected = Vec::new();

        for command in commands {
            let (code, _, err) = p.invoke(command, &DEV);
            expected.extend(failed_start());

            assert_eq!(code, EXIT_FAILURE, "{command:?}: {err}");
            assert!(err.contains(why), "{command:?}: {err}");
            assert_eq!(starts(&p), expected, "{command:?}: {err}");
        }
    }
}

#[test]
fn why_a_node_could_not_start_is_in_the_log_and_not_in_the_audit_entry() {
    for (damage, why) in FAILURES {
        let p = started();
        damage(&p);

        log_with(&p, None, || {
            ingest(&p);
        });

        let mut logged = logged_lines(&p);
        logged.retain(|line| line["msg"] == "node start failed");
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert_eq!(logged[0]["level"], "warn");
        let cause = logged[0]["fields"]["cause"].as_str().unwrap();
        assert!(cause.starts_with(why), "{cause}");
        assert!(!audit_text(&p).contains(why), "{why}");
    }
}

#[test]
fn a_failed_start_the_audit_log_cannot_take_is_said() {
    let said = [
        (junk_store as Damage, "; audit the node's start: "),
        (unread_seats, "parinn: audit the node's start: "),
    ];
    for (damage, unaudited) in said {
        let p = started();
        damage(&p);
        let audit_dir = p.parinn_home().join("audit");
        let _ = std::fs::remove_dir_all(&audit_dir);
        std::fs::write(&audit_dir, "").unwrap();
        set_mode(&audit_dir, 0o600);

        let (code, _, err) = ingest(&p);

        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert!(err.contains(unaudited), "{err}");
    }
}

#[test]
fn a_start_refused_for_a_cause_with_a_counter_of_its_own_feeds_that_one_alone() {
    let refusals: [(Damage, &str); 4] = [
        (older_store, "store_format_refused"),
        (unknown_digests, "digest_refused"),
        (no_device_key, "device_key_missing"),
        (untagged_device_key, "algorithm_refused"),
    ];
    for (damage, counter) in refusals {
        let p = started();
        damage(&p);

        let (code, _, err) = ingest(&p);

        assert_eq!(code, EXIT_FAILURE, "{counter}: {err}");
        let fed: Vec<String> = starts(&p).into_iter().map(|e| e.1).collect();
        assert_eq!(fed, [counter], "{err}");
    }
}
