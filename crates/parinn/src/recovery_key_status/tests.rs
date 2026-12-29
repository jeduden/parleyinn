use super::*;
use key::KeyError;

fn unreadable() -> KeptRecoveryKey {
    KeptRecoveryKey::Unreadable(KeyError::Unavailable {
        entry: "recovery".to_owned(),
        reason: "locked\nout".to_owned(),
    })
}

#[test]
fn each_state_has_its_own_name() {
    let names = [
        KeptRecoveryKey::Kept,
        KeptRecoveryKey::Missing,
        KeptRecoveryKey::Mismatched,
        unreadable(),
    ]
    .map(|k| name(&k));

    assert_eq!(names, ["kept", "missing", "mismatched", "unreadable"]);
}

#[test]
fn only_the_kept_recovery_key_is_no_failure() {
    assert_eq!(failure(&KeptRecoveryKey::Kept), None);
    assert!(failure(&KeptRecoveryKey::Missing).is_some());
    assert!(failure(&KeptRecoveryKey::Mismatched).is_some());
    let why = failure(&unreadable()).unwrap();
    assert!(
        why.starts_with("cannot be read, so it is not checked: "),
        "{why}"
    );
    assert!(!why.contains('\n'), "{why}");
}

#[test]
fn a_finding_names_the_recovery_key() {
    assert_eq!(finding(&KeptRecoveryKey::Kept), None);
    assert_eq!(
        finding(&KeptRecoveryKey::Missing).as_deref(),
        Some("recovery key: missing from the key store, so the device key cannot be rotated")
    );
}

#[test]
fn the_line_says_it_is_kept_or_why_not() {
    assert_eq!(
        line(&KeptRecoveryKey::Kept),
        "recovery key: kept, as the device key's key event commits to it"
    );
    assert_eq!(
        line(&KeptRecoveryKey::Missing),
        "recovery key: missing from the key store, so the device key cannot \
         be rotated"
    );
}
