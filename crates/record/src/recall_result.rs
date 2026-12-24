//! The events a recorded line names in an envelope, and which of them it
//! is a recall result of (SEC-31). An agent receives what it recalls in
//! an envelope that names each event it holds by its full address
//! (RCL-08), and its harness writes that text into the transcript as JSON
//! inside JSON. So a recorded line holds it escaped any number of times,
//! or cut short, and it is read here as text, never parsed.

use std::cmp::Ordering;

use crate::event::Provenance;
use crate::id::{Address, FULL};

/// The key an envelope opens with, and so what marks a text as holding
/// one.
pub const ENVELOPE_KEY: &str = "parinn_envelope";

/// The names the harness gives ParleyInn's own MCP server: the one
/// `parinn install` registers, and the one of ParleyInn's plugin (ASM-07).
pub const OWN_SERVERS: [&str; 2] = ["parinn", "plugin_parinn_parinn"];

/// The key of an item's address, its quotes left out.
const ADDRESS_KEY: &str = "address";

/// An event a line names in an item of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named {
    pub address: Address,
    /// Whether the line is a recall result that holds a copy of the
    /// event: ParleyInn's own MCP server returned it, and its own envelope
    /// names the event. Such a line holds nothing but copies of recorded
    /// events. Any other line may quote an envelope, forge one or hold
    /// more beside it, so whether it holds a copy cannot be told.
    pub recalled: bool,
}

/// The events the envelopes in `text`, a line of `class`, name in their
/// items. A range that a tombstone or a quarantine marker names holds no
/// content and is not read, nor is an address `text` only mentions or one
/// it is cut short in.
#[must_use]
pub fn named(class: &Provenance, text: &str) -> Vec<Named> {
    if !text.contains(ENVELOPE_KEY) {
        return Vec::new();
    }
    let own = own_quote(class, text);

    text.match_indices(FULL)
        .filter_map(|(at, _)| {
            let (before, value) = text.split_at_checked(at)?;
            let quote = item_quote(before)?;
            let address = address_in(value, quote)?;

            Some(Named {
                address,
                recalled: own == Some(quote),
            })
        })
        .collect()
}

/// The quote that opens the keys of the envelope ParleyInn's own MCP
/// server returned, when `text`, a line of `class`, is what it returned:
/// the one escaped least, as an item's content is escaped once more than
/// the envelope around it. That envelope is all the server returned, so
/// one with words before it is not that: a person's, say, who declined
/// the call and quotes one in saying why.
fn own_quote<'t>(class: &Provenance, text: &'t str) -> Option<&'t str> {
    if !matches!(class, Provenance::Mcp(server) if OWN_SERVERS.contains(&server.as_str())) {
        return None;
    }
    let keys = text.match_indices(ENVELOPE_KEY).filter_map(|(at, _)| {
        let before = text.get(..at)?;
        let quote = quote_at_end(before)?;

        Some((quote, opens_its_text(before, quote)))
    });

    keys.reduce(|least, next| match least.0.len().cmp(&next.0.len()) {
        Ordering::Less => least,
        Ordering::Equal => (least.0, least.1 && next.1),
        Ordering::Greater => next,
    })
    .and_then(|(quote, opens)| opens.then_some(quote))
}

/// Whether the envelope whose first key `quote`, the end of `before`,
/// opens is the whole of the text that holds it: no text at all, or one
/// opened just before it by a quote escaped once less, half as long.
fn opens_its_text(before: &str, quote: &str) -> bool {
    let around = before
        .strip_suffix(quote)
        .and_then(|before| before.strip_suffix('{'));

    around.is_some_and(|around| {
        quote.len() == 1 || quote_at_end(around).is_some_and(|q| q.len() * 2 == quote.len())
    })
}

/// The quote `before` ends in, with the backslashes that escape it.
fn quote_at_end(before: &str) -> Option<&str> {
    let escaped = before.strip_suffix('"')?.trim_end_matches('\\');

    before.get(escaped.len()..)
}

/// The quote that opens an item's address, with the backslashes that
/// escape it, when `before` ends in one after the item's key: a key
/// quoted alike, then a colon.
fn item_quote(before: &str) -> Option<&str> {
    let quote = quote_at_end(before)?;
    let key = before.strip_suffix(quote)?.trim_end_matches(' ');
    let key = key.strip_suffix(':')?.trim_end_matches(' ');

    let opened = key
        .strip_suffix(quote)?
        .strip_suffix(ADDRESS_KEY)?
        .strip_suffix(quote)?;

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
