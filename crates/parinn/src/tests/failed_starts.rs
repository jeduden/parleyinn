//! The parinn tests of a node that cannot start: whatever starts it says
//! why, and audits and counts it once (OPS-01, I6).

use super::part4::store_sql;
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
