//! The parinn tests, part six: the refusals of a key or signature for
//! its signature algorithm, and of a stored digest for its hash.

use super::*;
use failed_starts::unknown_digests;
use part4::{audit_text, store_sql};

/// What each refusal of an older format tells the person to do.
const REMEDY: &str = "move the parinn home aside and regenerate it";

/// What `parinn status --json` counts as `algorithm_refused`.
fn counted(p: &Process) -> u64 {
    let (_, out, _) = p.invoke(&["status", "--json"], &DEV);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();

    v["counters"]["algorithm_refused"]["total"]
        .as_u64()
        .unwrap_or(0)
}

#[test]
fn verify_refuses_and_counts_an_untagged_certificate() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    store_sql(
        &p,
        "CREATE TABLE kept AS SELECT writer, certificate FROM seats",
    );
    store_sql(
        &p,
        "UPDATE seats SET certificate = replace(certificate, 'ed25519:', '')",
    );

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    assert!(err.contains(REMEDY), "{err}");
    assert!(audit_text(&p).contains("algorithm_refused"));
    // `status` opens the node, so the certificates are put back first.
    store_sql(
        &p,
        "UPDATE seats SET certificate =
             (SELECT certificate FROM kept WHERE kept.writer = seats.writer);
         DROP TABLE kept",
    );
    assert_eq!(counted(&p), 1);
}

#[test]
fn an_untagged_device_key_is_refused_and_counted_by_verify_and_ingest() {
    for command in ["verify", "ingest"] {
        let p = Process::new();
        let transcript = p.transcript("a\n");
        p.invoke(&["ingest", "--path", &transcript], &DEV);
        let key = p.parinn_home().join("keys/device.key");
        let tagged = std::fs::read_to_string(&key).unwrap();
        std::fs::write(&key, tagged.replace("ed25519:", "")).unwrap();
        assert!(!audit_text(&p).contains("algorithm_refused"));
        let args: &[&str] = if command == "verify" {
            &["verify"]
        } else {
            &["ingest", "--path", &transcript]
        };

        let (code, _, err) = p.invoke(args, &DEV);

        assert_eq!(code, EXIT_FAILURE, "{command}: {err}");
        assert!(err.contains(REMEDY), "{command}: {err}");
        assert!(audit_text(&p).contains("algorithm_refused"), "{command}");
        std::fs::write(&key, &tagged).unwrap();
        assert_eq!(counted(&p), 1, "{command}");
    }
}

#[test]
fn a_start_on_a_classical_recovery_key_digest_is_refused_and_counted() {
    let p = Process::new();
    let transcript = p.transcript("a\n");
    p.invoke(&["ingest", "--path", &transcript], &DEV);
    store_sql(
        &p,
        "CREATE TABLE kept AS SELECT writer, seq, content FROM events;
         UPDATE events SET content = json_set(json_remove(content, '$.recovery_key'),
             '$.recovery', hex(zeroblob(32)))
         WHERE kind = 'key_event'",
    );

    let (code, _, err) = p.invoke(&["ingest", "--path", &transcript], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(
        err.contains("a recovery key digest names no algorithm set"),
        "{err}"
    );
    assert!(err.contains(REMEDY), "{err}");
    assert!(audit_text(&p).contains("algorithm_refused"));
    // `status` opens the node, so the key event is put back first.
    store_sql(
        &p,
        "UPDATE events SET content = (SELECT content FROM kept
             WHERE kept.writer = events.writer AND kept.seq = events.seq);
         DROP TABLE kept",
    );
    assert_eq!(counted(&p), 1);
}

#[test]
fn verify_refuses_and_counts_a_digest_of_a_hash_the_store_does_not_record() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript(CLEAN_LINE)], &DEV);
    unknown_digests(&p);

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    assert!(err.contains("a digest of an unknown hash"), "{err}");
    let detail = "a stored digest of the record is of a hash the store does not record";
    assert_eq!(
        unread_acts::counted(&p, "digest_refused"),
        [("verify".to_owned(), detail.to_owned())]
    );
}

#[test]
fn verify_says_when_it_cannot_audit_an_algorithm_refusal() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    store_sql(
        &p,
        "UPDATE seats SET certificate = replace(certificate, 'ed25519:', '')",
    );
    let audit_dir = p.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit_dir).unwrap();
    std::fs::write(&audit_dir, "").unwrap();
    set_mode(&audit_dir, 0o600);

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    let said = err
        .lines()
        .find_map(|l| l.strip_prefix("parinn verify: audit the refusal: "));
    assert!(
        said.is_some_and(|cause| cause.contains("File exists")),
        "{err}"
    );
}

#[test]
fn verify_names_and_counts_a_later_key_event_whose_signature_is_wrong() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    let mut store = store::Store::open(&p.parinn_home().join("store.db")).unwrap();
    let minted = store
        .writers()
        .unwrap()
        .into_iter()
        .map(|w| store.log(w).unwrap().remove(0))
        .find(|s| s.link.header.kind == record::event::EventKind::KeyEvent)
        .unwrap();
    let writer = minted.link.header.address.writer;
    // The inception with another recovery key's digest under its
    // signature: what a process without the device key can write.
    let mut content = minted.content.unwrap();
    let digest = content["recovery_key"].to_string();
    let i = digest.find("sha384:").unwrap() + "sha384:".len();
    let other = if digest[i..].starts_with('0') {
        "1"
    } else {
        "0"
    };
    let forged = format!("{}{other}{}", &digest[..i], &digest[i + 1..]);
    content["recovery_key"] = serde_json::from_str(&forged).unwrap();
    let event = store::NewEvent {
        kind: record::event::EventKind::KeyEvent,
        provenance: record::event::Provenance::Structural,
        content,
        commitment_key: record::commitment::CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    store.append(writer, &[event]).unwrap();
    let at = store.log(writer).unwrap().len();
    drop(store);

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_eq!(code, EXIT_INTEGRITY, "{err}");
    assert!(
        err.contains(&format!(
            "/{at} does not check: a key_event signature does not verify"
        )),
        "{err}"
    );
    let (_, out, _) = p.invoke(&["status", "--json"], &DEV);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["counters"]["key_event_void"]["total"], 1, "{out}");
}
