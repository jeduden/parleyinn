//! The addresses a recorded recall result names (SEC-31). An agent
//! receives what it recalls in an envelope that names each event it
//! holds by its full address (RCL-08), and its harness writes that text
//! into the transcript as JSON inside JSON. So a recorded line holds it
//! escaped any number of times, or cut short, and it is read here as
//! text, never parsed.

use crate::id::{Address, FULL};

/// The key an envelope opens with, and so what marks a text as holding a
/// recall result.
pub const MARK: &str = "parinn_envelope";

/// The addresses the items of the recall results in `text` name: `text`
/// holds a copy of each event's content. A range that a tombstone or a
/// quarantine marker names holds no content and is not read.
#[must_use]
pub fn addresses(text: &str) -> Vec<Address> {
    if !text.contains(MARK) {
        return Vec::new();
    }

    text.match_indices(FULL)
        .filter(|(at, _)| is_address_value(&text[..*at]))
        .filter_map(|(at, _)| address_at(&text[at..]))
        .collect()
}

/// Whether `before` ends in the key of an item's address.
fn is_address_value(before: &str) -> bool {
    before
        .trim_end_matches(['"', '\\', ':', ' '])
        .ends_with("address")
}

/// The full address `text` starts with.
fn address_at(text: &str) -> Option<Address> {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '/'))
        .unwrap_or(text.len());

    Address::parse(&text[..end])
        .ok()
        .map(|(address, _)| address)
}

#[cfg(test)]
mod tests;
