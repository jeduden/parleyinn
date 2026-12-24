//! `parinn doctor` and `parinn status` on the recovery key the node
//! keeps (OPS-03).

use super::*;

const MISMATCHED: &str = "the recovery key does not match the digest the device key's key event \
     commits to, so it cannot sign that key's rotation";

/// A home whose node has started, and the file its recovery key is in.
fn started() -> (Process, PathBuf) {
    let p = Process::new();
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    let entry = p.parinn_home().join("keys/recovery.key");
    (p, entry)
}

/// What `status --json` says of the recovery key.
fn shown(p: &Process) -> Value {
    let (code, out, err) = p.invoke(&["status", "--json"], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    serde_json::from_str::<Value>(&out).unwrap()["keys"]["recovery_key"].clone()
}

#[test]
fn doctor_fails_on_a_mismatched_recovery_key_and_status_shows_it() {
    let (p, entry) = started();
    assert_eq!(shown(&p), "kept");
    let (_, others) = started_keeping_another();
    std::fs::write(&entry, others).unwrap();

    let (code, out, err) = p.invoke(&["doctor"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        "no counter rose since the counters were last acknowledged\n"
    );
    assert_eq!(err, format!("parinn doctor: {MISMATCHED}\n"));
    assert_eq!(shown(&p), "mismatched");
    let (_, out, _) = p.invoke(&["status"], &DEV);
    assert!(
        out.contains(&format!("\nrecovery key: {MISMATCHED}\n")),
        "{out}"
    );
}

/// Another started home, and the text of its recovery key's entry.
fn started_keeping_another() -> (Process, String) {
    let (p, entry) = started();
    let text = std::fs::read_to_string(entry).unwrap();
    (p, text)
}

#[test]
fn doctor_fails_on_a_missing_recovery_key_whatever_was_acknowledged() {
    let (p, entry) = started();
    std::fs::remove_file(entry).unwrap();
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);

    let (code, out, err) = p.invoke(&["doctor", "--json"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        "{\"commands\":[],\"recovery_key\":\"missing\",\"risen\":{}}\n"
    );
    assert_eq!(
        err,
        "parinn doctor: the recovery key is missing from the key store, so the device key cannot \
         be rotated\n"
    );
    assert_eq!(shown(&p), "missing");
}
