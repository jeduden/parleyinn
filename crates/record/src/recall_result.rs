//! The addresses a recorded recall result names (SEC-31). An agent
//! receives what it recalls in an envelope that names each event it
//! holds by its full address (RCL-08), and its harness writes that text
//! into the transcript as JSON inside JSON. So a recorded line holds it
//! escaped any number of times, or cut short, and it is read here as
//! text, never parsed.

use crate::event::Provenance;
use crate::id::{Address, FULL};

/// The key an envelope opens with, and so what marks a text as holding a
/// recall result.
pub const ENVELOPE_KEY: &str = "parinn_envelope";

/// The classes of a line that is no tool's result, so holds no recall
/// result an agent received: what a person typed, and what the model
/// wrote or called a tool with, may quote one. A line of any other class
/// may be a tool's result: one whose call was not read, or that drifted
/// from its recorded shape, is `harness_text`, one that does not parse
/// `unparsed`.
pub const QUOTING: [Provenance; 3] = [
    Provenance::User,
    Provenance::Assistant,
    Provenance::ToolCall,
];

/// The key of an item's address, its quotes left out.
const ADDRESS_KEY: &str = "address";

/// The addresses the items of the recall results in `text` name: `text`
/// holds a copy of each event's content. A range that a tombstone or a
/// quarantine marker names holds no content and is not read, nor is an
/// address `text` only mentions or one it is cut short in.
#[must_use]
pub fn addresses(text: &str) -> Vec<Address> {
    if !text.contains(ENVELOPE_KEY) {
        return Vec::new();
    }

    text.match_indices(FULL)
        .filter_map(|(at, _)| {
            let (before, value) = text.split_at_checked(at)?;
            address_in(value, item_quote(before)?)
        })
        .collect()
}

/// The quote that opens an item's address, with the backslashes that
/// escape it, when `before` ends in one after the item's key: a key
/// quoted alike, then a colon.
fn item_quote(before: &str) -> Option<&str> {
    let escaped = before.strip_suffix('"')?.trim_end_matches('\\');
    let quote = before.get(escaped.len()..)?;
    let key = escaped.trim_end_matches(' ').strip_suffix(':')?;
    let key = key.trim_end_matches(' ').strip_suffix(quote)?;

    let opened = key.strip_suffix(ADDRESS_KEY)?.strip_suffix(quote)?;

    (!opened.ends_with('\\')).then_some(quote)
}

/// The full address `value` starts with, when `quote` closes it. It ends
/// at the first quote or escape, and a value begins after one, so no two
/// of a text are read over the same part of it, however hostile.
fn address_in(value: &str, quote: &str) -> Option<Address> {
    let (address, rest) = value.split_at_checked(value.find(['"', '\\'])?)?;
    if !rest.starts_with(quote) {
        return None;
    }

    Address::parse(address).ok().map(|(address, _)| address)
}

#[cfg(test)]
mod tests;
