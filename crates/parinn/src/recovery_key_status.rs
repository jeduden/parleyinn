//! What `parinn status` and `parinn doctor` say of the recovery key the
//! node keeps (OPS-03).

use administration::recovery_key::KeptRecoveryKey;

/// The state's name in `--json`.
pub(crate) fn name(kept: &KeptRecoveryKey) -> &'static str {
    match kept {
        KeptRecoveryKey::Kept => "kept",
        KeptRecoveryKey::Missing => "missing",
        KeptRecoveryKey::Mismatched => "mismatched",
        KeptRecoveryKey::Unreadable(_) => "unreadable",
    }
}

/// Why it is not the recovery key to keep, as `parinn doctor` and
/// `parinn status` say it after its name; none when it is kept.
fn failure(kept: &KeptRecoveryKey) -> Option<String> {
    match kept {
        KeptRecoveryKey::Kept => None,
        KeptRecoveryKey::Missing => {
            Some("missing from the key store, so the device key cannot be rotated".to_owned())
        }
        KeptRecoveryKey::Mismatched => Some(
            "does not match the digest the device key's key event commits to, \
             so it cannot sign that key's rotation"
                .to_owned(),
        ),
        KeptRecoveryKey::Unreadable(e) => Some(format!(
            "cannot be read, so it is not checked: {}",
            crate::event::inline(&e.to_string())
        )),
    }
}

/// `parinn doctor`'s finding on it; none when it is kept.
pub(crate) fn finding(kept: &KeptRecoveryKey) -> Option<String> {
    failure(kept).map(|why| format!("recovery key: {why}"))
}

/// `parinn status`'s line on it.
pub(crate) fn line(kept: &KeptRecoveryKey) -> String {
    finding(kept).unwrap_or_else(|| {
        "recovery key: kept, as the device key's key event commits to it".to_owned()
    })
}

#[cfg(test)]
mod tests;
