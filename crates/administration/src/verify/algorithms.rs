//! The signature algorithms `parinn verify` holds the record's key
//! events to (PRV-12).

use std::collections::BTreeMap;

use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::KeyEvent;
use record::event::EventKind;
use record::id::{Address, WriterId};
use serde_json::Value;
use store::Stored;

use super::VerifyError;

/// Checks the signature algorithms of every key event before anything
/// reads them as inceptions, so that a refused one is named for what it
/// is rather than as a missing inception: each parses, and a device
/// seat's `minted` of the key that certified it holds that key's
/// signature list.
pub(super) fn key_events(
    certs: &BTreeMap<WriterId, SeatCertificate>,
    held: &BTreeMap<WriterId, Vec<Stored>>,
    full: &dyn Fn(Address) -> String,
) -> Result<(), VerifyError> {
    for (writer, log) in held {
        let device_key = certs
            .get(writer)
            .filter(|c| c.seat_kind == SeatKind::Device)
            .map(|c| c.certifying_key);
        let events = log
            .iter()
            .filter(|s| s.link.header.kind == EventKind::KeyEvent);
        for stored in events {
            let content = stored.content.as_ref().unwrap_or(&Value::Null);
            let checked = KeyEvent::from_value(content).and_then(|e| match device_key {
                Some(key) if e.key == key.fingerprint() => e.check_minted(&key),
                _ => Ok(()),
            });
            if let Err(source) = checked
                && source.is_algorithm_refusal()
            {
                return Err(VerifyError::Algorithm {
                    class: "key_event",
                    at: full(stored.link.header.address),
                    source,
                });
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
