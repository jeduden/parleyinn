//! The parinn tests of a principal act whose content cannot be read back
//! from the payload store: what records goes on without the accepted
//! configuration, and counts it (I6, I9).

use super::*;

/// A process whose record holds a quarantine of run `r` over 8 KiB, its
/// content in the payload store.
pub(crate) fn with_a_large_act() -> Process {
    let p = Process::new();
    take_a_large_act(&p);

    p
}

fn take_a_large_act(p: &Process) {
    let reason = "x".repeat(9000);
    let add = ["quarantine", "add", "--run", "r", "--reason", &reason];
    let (code, _, err) = p.invoke(&add, &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
}

/// A process whose node identity changed after a large act: the replaced
/// device seat holds that act, which cannot be read back, and the node's
/// own the pin at the address returned.
pub(crate) fn with_an_unread_act_of_a_replaced_seat() -> (Process, String) {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    take_a_large_act(&p);
    std::fs::write(&id, "second").unwrap();
    let (code, out, err) = p.invoke(&["pin", "add", "Never push to main"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    lose_payloads(&p);
    let pin = out.trim().strip_prefix("pinned at ").unwrap().to_owned();

    (p, pin)
}

/// Removes every payload of `p`'s store.
pub(crate) fn lose_payloads(p: &Process) {
    let payloads = std::fs::read_dir(p.parinn_home().join("payloads")).unwrap();
    for payload in payloads {
        std::fs::remove_file(payload.unwrap().path()).unwrap();
    }
}

/// A process whose record holds an act that cannot be read back.
fn with_an_unread_act() -> Process {
    let p = with_a_large_act();
    lose_payloads(&p);

    p
}

/// Ingests one line in `p`: the exit code and what stderr says.
fn ingest(p: &Process) -> (u8, String) {
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(CLEAN_LINE)], &DEV);

    (code, err)
}

/// The operation and detail of each audit entry of `p` that feeds
/// `counter`.
pub(crate) fn counted(p: &Process, counter: &str) -> Vec<(String, String)> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| (e.operation, e.detail))
        .collect()
}

fn store(p: &Process) -> Store {
    Store::open(&p.parinn_home().join("store.db")).unwrap()
}

#[test]
fn a_hook_handler_counts_acts_it_cannot_read_and_still_holds_its_observation() {
    let mut p = with_an_unread_act();
    p.lines = vec![crate::hook_handlers::tests::session_start(
        &p, "s1", "startup",
    )];

    let ran = p.invoke(&["hook", "SessionStart"], &DEV);

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let failure = ("hook SessionStart".to_owned(), "acts not read".to_owned());
    assert_eq!(counted(&p, "hook_failed"), [failure]);
    assert_eq!(store(&p).hook_observations().unwrap().len(), 1);
}

#[test]
fn an_ingest_counts_acts_it_cannot_read_and_still_records() {
    let p = with_an_unread_act();

    let (code, err) = ingest(&p);

    assert_eq!(code, EXIT_OK, "{err}");
    let said = "parinn ingest: read the accepted configuration: ";
    assert!(err.starts_with(said), "{err}");
    let detail = "accepted configuration not read";
    let failure = ("ingest".to_owned(), detail.to_owned());
    assert_eq!(counted(&p, "settings_layer_invalid"), [failure]);
    assert_eq!(store(&p).ingested_runs().unwrap().len(), 1);
}

#[test]
fn an_ingest_says_when_it_cannot_count_acts_it_cannot_read() {
    let p = with_an_unread_act();
    let audit_dir = p.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit_dir).unwrap();
    std::fs::write(&audit_dir, "").unwrap();
    set_mode(&audit_dir, 0o600);

    let (_, err) = ingest(&p);

    assert!(err.contains("parinn ingest: audit the settings: "), "{err}");
}
