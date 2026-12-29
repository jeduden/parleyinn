//! The parinn tests of a principal act whose content cannot be read back
//! from the payload store: what records goes on without the accepted
//! configuration, and counts it (I6, I9); a search is refused, says what
//! could not be read, and is counted (I6, OPS-01, RCL-04).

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

/// What a search that cannot read a quarantine answers: the quarantine
/// set failed, not the search index.
const UNREAD: &str = "the quarantine set cannot be read: run parinn verify";

/// The entry a search that cannot read a quarantine leaves under
/// `recall_refused`: one, whatever it was asked through.
fn one_failed_search() -> [(String, String); 1] {
    let detail = "a call was refused: the quarantine set could not be read";

    [("event_search".to_owned(), detail.to_owned())]
}

#[test]
fn an_mcp_search_that_cannot_read_an_act_says_so_and_is_counted_once() {
    let mut p = with_an_unread_act();
    let search = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"event_search","arguments":{"query":"alpha","scope":"room"}}}"#;
    p.lines = vec![search.to_owned()];

    let (code, out, err) = p.invoke(&["mcp"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let reply: Value = serde_json::from_str(out.trim_end()).unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert_eq!(reply["result"]["content"][0]["text"], UNREAD);
    assert_eq!(counted(&p, "recall_refused"), one_failed_search());
}

#[test]
fn an_event_search_that_cannot_read_an_act_is_counted_once_at_a_terminal_and_not() {
    for terminal in [true, false] {
        let mut p = with_an_unread_act();
        p.terminal = terminal;

        let (code, out, err) = p.invoke(&["event", "search", "alpha"], &DEV);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{terminal}");
        // Off a terminal the redaction patterns are read first, and that
        // the accepted configuration cannot be is a line of its own.
        let said = format!("parinn event: {UNREAD}");
        assert_eq!(err.lines().last(), Some(said.as_str()), "{terminal}");
        let failed = counted(&p, "recall_refused");
        assert_eq!(failed, one_failed_search(), "{terminal}");
    }
}

#[test]
fn a_failed_read_is_logged_with_its_cause_at_a_terminal_and_not() {
    for terminal in [true, false] {
        let mut p = with_an_unread_act();
        p.terminal = terminal;

        log_with(&p, None, || {
            p.invoke(&["event", "search", "alpha"], &DEV);
        });

        let logged = logged_lines(&p);
        let failed: Vec<&Value> = logged
            .iter()
            .filter(|line| line["msg"] == "recall read failed")
            .collect();
        assert_eq!(failed.len(), 1, "{terminal}: {logged:?}");
        assert_eq!(failed[0]["level"], "warn");
        assert_eq!(failed[0]["fields"]["tool"], "event_search");
        let cause = failed[0]["fields"]["cause"].as_str().unwrap();
        assert!(cause.starts_with("the payload of "), "{cause}");
    }
}

/// SEC-12, I6: at a terminal and not, a search is refused, names the act
/// to release and is counted, once a widening quarantine's selector does
/// not read.
#[test]
fn a_search_under_a_widening_quarantine_that_does_not_read_names_its_act_and_is_counted() {
    for terminal in [true, false] {
        let mut p = Process::new();
        let (code, _, err) = p.invoke(&["quarantine", "add", "--run", "r", "--reason", "x"], &DEV);
        assert_eq!(code, EXIT_OK, "{err}");
        rusqlite::Connection::open(p.parinn_home().join("store.db"))
            .unwrap()
            .execute(
                "UPDATE events SET content = json_set(content, '$.selector', 'x', '$.class', 'widening') \
                 WHERE json_valid(content) AND json_extract(content, '$.act') = 'quarantine_add'",
                [],
            )
            .unwrap();
        p.terminal = terminal;

        let (code, out, err) = p.invoke(&["event", "search", "alpha"], &DEV);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{terminal}");
        let release = "parinn quarantine release --range ";
        assert!(err.contains(release), "{terminal}: {err}");
        let detail = "a call was refused: the selector of a widening quarantine could not be read";
        let refused = ("event_search".to_owned(), detail.to_owned());
        assert_eq!(counted(&p, "recall_refused"), [refused], "{terminal}");
    }
}
