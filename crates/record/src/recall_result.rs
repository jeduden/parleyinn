//! The events a recorded line names in an envelope, and which of them it
//! is a recall result of (SEC-31). An agent receives what it recalls in
//! an envelope that names each event it holds by its full address
//! (RCL-08), and its harness writes that text into the transcript as JSON
//! inside JSON. A recall result is told by that structure alone: it is a
//! line of ParleyInn's own MCP server's class whose tool results are
//! envelopes and nothing else. Any other line may hold an envelope
//! anywhere, escaped any number of times or cut short, so what it names
//! is read as text, never parsed.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::event::Provenance;
use crate::id::{Address, FULL};

/// The key an envelope opens with, and so what marks a text as holding
/// one.
pub const ENVELOPE_KEY: &str = "parinn_envelope";

/// The names the harness gives ParleyInn's own MCP server: the one
/// `parinn install` registers, and the one of ParleyInn's plugin (ASM-07).
pub const OWN_SERVER_NAMES: [&str; 2] = ["parinn", "plugin_parinn_parinn"];

/// The key of an item's address, its quotes left out.
const ADDRESS_KEY: &str = "address";

/// An event a line names in an item of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedEvent {
    pub address: Address,
    /// Whether the line is a recall result that holds a copy of the
    /// event: ParleyInn's own MCP server returned the envelope that names
    /// it. Such a line holds nothing but copies of recorded events. Any
    /// other line may quote an envelope, forge one or hold more beside
    /// it, so whether it holds a copy cannot be told.
    pub recalled: bool,
}

/// The events the envelopes in `text`, a line of `class`, name in their
/// items, each once, by address. A range that a tombstone or a quarantine
/// marker names holds no content and is not read, nor is an address
/// `text` only mentions or one it is cut short in.
#[must_use]
pub fn named_events(class: &Provenance, text: &str) -> Vec<NamedEvent> {
    if !text.contains(ENVELOPE_KEY) {
        return Vec::new();
    }
    let mut named: BTreeMap<Address, bool> = BTreeMap::new();
    named.extend(quoted(text).map(|address| (address, false)));
    named.extend(recalled(class, text).into_iter().map(|a| (a, true)));

    named
        .into_iter()
        .map(|(address, recalled)| NamedEvent { address, recalled })
        .collect()
}

/// How many bytes before a piece are read with it again, as an item may
/// have begun in them: more than its key and address take, escaped up to
/// nine times over.
const ITEM: usize = 4 << 10;

/// The events the envelopes in a line too long to hold name in their
/// items (SEC-05), read as its text comes. One call returns a bounded
/// text (RCL-03), so no recall result is that long: the line may hold a
/// copy of each, and no more is told.
#[derive(Debug, Default)]
pub struct Naming {
    /// The last bytes that came: an item may have begun in them.
    held: Vec<u8>,
    /// Whether an envelope's key came.
    enveloped: bool,
    named: BTreeSet<Address>,
}

impl Naming {
    /// Takes the next `bytes` of the text.
    pub fn push(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
        let text = String::from_utf8_lossy(&self.held);
        self.enveloped |= text.contains(ENVELOPE_KEY);
        self.named.extend(quoted(&text));
        self.held.drain(..self.held.len().saturating_sub(ITEM));
    }

    /// The events named, as [`named_events`] gives them.
    #[must_use]
    pub fn finish(self) -> Vec<NamedEvent> {
        let named = self.named.into_iter().filter(|_| self.enveloped);

        named
            .map(|address| NamedEvent {
                address,
                recalled: false,
            })
            .collect()
    }
}

/// The address of each item of the envelopes ParleyInn's own MCP server
/// returned, when `text`, a line of `class`, records its answers to an
/// agent's calls.
fn recalled(class: &Provenance, text: &str) -> Vec<Address> {
    let own = match class {
        Provenance::Mcp(server) => OWN_SERVER_NAMES.contains(&server.as_str()),
        _ => false,
    };
    let line = own.then(|| serde_json::from_str::<Value>(text).ok());

    line.flatten()
        .and_then(|line| returned(&line))
        .unwrap_or_default()
}

/// The address of each item of the envelopes that are the tool results of
/// the transcript line `line`; none when one of its results is anything
/// else, such as the words a person declined the call with.
fn returned(line: &Value) -> Option<Vec<Address>> {
    let mut addresses = Vec::new();
    for result in line["message"]["content"].as_array()? {
        let content = &result["content"];
        let texts: Vec<Option<&str>> = match content.as_array() {
            Some(blocks) => blocks.iter().map(|b| b["text"].as_str()).collect(),
            None => vec![content.as_str()],
        };
        for text in texts {
            addresses.extend(items(text?)?);
        }
    }

    Some(addresses)
}

/// The address of each item of the envelope `text` is; none when it is
/// not one from its first character to its last.
fn items(text: &str) -> Option<Vec<Address>> {
    let envelope: Value = serde_json::from_str(text).ok()?;
    envelope.get(ENVELOPE_KEY)?;
    let items = envelope["items"].as_array()?.iter();
    let named = items.filter_map(|item| Address::parse(item[ADDRESS_KEY].as_str()?).ok());

    Some(named.map(|(address, _)| address).collect())
}

/// The addresses `text` gives as an item's, wherever and however often
/// escaped they stand in it.
fn quoted(text: &str) -> impl Iterator<Item = Address> + '_ {
    text.match_indices(FULL).filter_map(|(at, _)| {
        let (before, value) = text.split_at_checked(at)?;

        address_in(value, item_quote(before)?)
    })
}

/// The quote that opens an item's address, with the backslashes that
/// escape it, when `before` ends in one after the item's key: a key
/// quoted alike, then a colon.
fn item_quote(before: &str) -> Option<&str> {
    let escaped = before.strip_suffix('"')?.trim_end_matches('\\');
    let quote = before.get(escaped.len()..)?;
    let key = escaped.trim_end_matches(' ');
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
