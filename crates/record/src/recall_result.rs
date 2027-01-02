//! The events a recorded line names in an envelope, and which of them it
//! is a recall result of (SEC-31). An agent receives what it recalls in
//! an envelope that names each event it holds by its full address
//! (RCL-03), and its harness writes that text into the transcript as JSON
//! inside JSON. A recall result is told by that structure alone: it is a
//! line of ParleyInn's own MCP server's class whose tool results are
//! envelopes and nothing else. A landmark holds names out of a whole
//! address range, so its envelope names every event of that range. Any other line may hold an envelope
//! anywhere, escaped any number of times or cut short, so what it names
//! is read as text, never parsed.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::event::Provenance;
use crate::id::{Address, AddressRange, FULL};
use crate::range::{Range, Writer};

/// The key an envelope opens with, and so what marks a text as holding
/// one.
pub const ENVELOPE_KEY: &str = "parinn_envelope";

/// The names the harness gives ParleyInn's own MCP server: the one
/// `parinn install` registers, and the one of ParleyInn's plugin (ASM-07).
pub const OWN_SERVER_NAMES: [&str; 2] = ["parinn", "plugin_parinn_parinn"];

/// The key of an item's address, its quotes left out.
const ADDRESS_KEY: &str = "address";

/// The key of a landmark's address range, its quotes left out.
const RANGE_KEY: &str = "address_range";

/// The events a line names in an item, or in a landmark, of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedEvents {
    pub range: AddressRange,
    /// How many of them a purge had erased when a landmark was derived
    /// from them, so that it holds nothing of theirs; none for an item.
    pub purged: u64,
    /// Whether the line is a recall result that holds a copy of the
    /// events: ParleyInn's own MCP server returned the envelope that names
    /// them. Such a line holds nothing but copies of recorded events. Any
    /// other line may quote an envelope, forge one or hold more beside
    /// it, so whether it holds a copy cannot be told.
    pub recalled: bool,
}

/// The events the envelopes in `text`, a line of `class`, name in their
/// items and landmarks, each range once, by address. What stands in an envelope for a purged
/// or quarantined event is no item: it gives a range and no content, so
/// there is no copy to keep and count. Nor does an address name an event
/// here that `text` only mentions or is cut short in.
#[must_use]
pub fn named_events(class: &Provenance, text: &str) -> Vec<NamedEvents> {
    if !text.contains(ENVELOPE_KEY) {
        return Vec::new();
    }
    let as_named = |range, purged, recalled| NamedEvents {
        range,
        purged,
        recalled,
    };
    let mut named: BTreeMap<AddressRange, NamedEvents> = quoted(text)
        .map(|range| (range, as_named(range, 0, false)))
        .collect();
    for (range, purged) in recalled(class, text) {
        // Of two landmarks of one range, the lower count decides: that one
        // was derived first, so it may hold what the other no longer does.
        let before = named.get(&range).filter(|n| n.recalled);
        let purged = before.map_or(purged, |n| n.purged.min(purged));
        named.insert(range, as_named(range, purged, true));
    }

    named.into_values().collect()
}

/// How many bytes before a piece are read with it again, as an item may
/// have begun in them: more than its key and address take while none of
/// its quotes has more than [`ESCAPES`] backslashes.
const ITEM: usize = 4 << 10;

/// The most backslashes that escape one quote of an item read from
/// pieces: those of nine levels of escaping. Where more stand in a row,
/// an item may name an event that is not read there.
const ESCAPES: usize = 511;

/// The text of a line too long to hold (SEC-05) and known to hold an
/// envelope's key ([`Keys`]), taken a piece at a time for the events the
/// envelopes in it name. One call returns a bounded
/// text (RCL-03), so no recall result is that long, as a test beside the
/// cap shows: the line may hold a copy of each event it names, and no
/// more is told.
#[derive(Debug, Default)]
pub struct Pieces {
    /// The last bytes taken.
    before: Vec<u8>,
    /// How many backslashes the last piece ended in.
    run: usize,
    too_deep: bool,
}

impl Pieces {
    /// Takes the next `piece`, and returns the events the items name that
    /// end in it or just before it. It keeps none of them, as a line may
    /// name any number.
    pub fn take(&mut self, piece: &[u8]) -> BTreeSet<AddressRange> {
        for byte in piece {
            self.run = if *byte == b'\\' { self.run + 1 } else { 0 };
            self.too_deep |= self.run > ESCAPES;
        }
        self.before.extend_from_slice(piece);
        let text = String::from_utf8_lossy(&self.before);
        let named = quoted(&text).collect();
        self.before.drain(..self.before.len().saturating_sub(ITEM));

        named
    }

    /// Whether the text is escaped too deep to tell every event its items
    /// name, so that it may name any.
    #[must_use]
    pub fn too_deep(&self) -> bool {
        self.too_deep
    }
}

/// The same text searched for an envelope's key: without one, no envelope
/// names what an item does, so nothing else need be read of it.
#[derive(Debug, Default)]
pub struct Keys {
    /// The last bytes taken: too few to hold the key.
    before: Vec<u8>,
}

impl Keys {
    /// Takes the next `piece`; whether the key ends in it.
    pub fn end_in(&mut self, piece: &[u8]) -> bool {
        self.before.extend_from_slice(piece);
        let found = String::from_utf8_lossy(&self.before).contains(ENVELOPE_KEY);
        let kept = ENVELOPE_KEY.len() - 1;
        self.before.drain(..self.before.len().saturating_sub(kept));

        found
    }
}

/// The events of each item and landmark of an envelope, and how many of
/// them it says a purge had erased.
type Held = Vec<(AddressRange, u64)>;

/// What the envelopes ParleyInn's own MCP server returned hold, when `text`, a line of `class`, records its answers to an
/// agent's calls.
fn recalled(class: &Provenance, text: &str) -> Held {
    let own = match class {
        Provenance::Mcp(server) => OWN_SERVER_NAMES.contains(&server.as_str()),
        _ => false,
    };
    let line = own.then(|| serde_json::from_str::<Value>(text).ok());

    line.flatten()
        .and_then(|line| returned(&line))
        .unwrap_or_default()
}

/// What the envelopes hold that are the tool results of
/// the transcript line `line`; none when one of its results is anything
/// else, such as the words a person declined the call with.
fn returned(line: &Value) -> Option<Held> {
    let mut held = Vec::new();
    for result in line["message"]["content"].as_array()? {
        let content = &result["content"];
        let texts: Vec<Option<&str>> = match content.as_array() {
            Some(blocks) => blocks.iter().map(|b| b["text"].as_str()).collect(),
            None => vec![content.as_str()],
        };
        for text in texts {
            held.extend(held_by(text?)?);
        }
    }

    Some(held)
}

/// What the envelope `text` is holds; none when it is not one from its
/// first character to its last.
fn held_by(text: &str) -> Option<Held> {
    let envelope: Value = serde_json::from_str(text).ok()?;
    envelope.get(ENVELOPE_KEY)?;
    let items = envelope["items"].as_array()?.iter();
    let items = items.filter_map(|item| Some((range(item[ADDRESS_KEY].as_str()?)?, 0)));
    let landmarks = envelope["structural"]["landmarks"].as_array();
    let landmarks = landmarks.into_iter().flatten().filter_map(|landmark| {
        let purged = landmark["purged"].as_u64().unwrap_or_default();

        Some((range(landmark[RANGE_KEY].as_str()?)?, purged))
    });

    Some(items.chain(landmarks).collect())
}

/// The events `text` names, an address or a range that gives the writer's
/// id: a label tells no writer without the store that assigned it.
fn range(text: &str) -> Option<AddressRange> {
    let named = Range::parse(text).ok()?;
    let Writer::Id(writer) = named.writer else {
        return None;
    };

    Some(AddressRange {
        first: Address::new(writer, named.from),
        last: named.to,
    })
}

/// The ranges `text` gives as an item's or a landmark's, wherever and
/// however often escaped they stand in it.
fn quoted(text: &str) -> impl Iterator<Item = AddressRange> + '_ {
    text.match_indices(FULL).filter_map(|(at, _)| {
        let (before, value) = text.split_at_checked(at)?;

        range_in(value, item_quote(before)?)
    })
}

/// The quote that opens an item's address or a landmark's range, with the backslashes that
/// escape it, when `before` ends in one after the item's key: a key
/// quoted alike, then a colon.
fn item_quote(before: &str) -> Option<&str> {
    let escaped = before.strip_suffix('"')?.trim_end_matches('\\');
    let quote = before.get(escaped.len()..)?;
    let key = escaped.trim_end_matches(' ');
    let key = key.strip_suffix(':')?.trim_end_matches(' ');

    let key = key.strip_suffix(quote)?;
    let opened = [ADDRESS_KEY, RANGE_KEY]
        .iter()
        .find_map(|name| key.strip_suffix(name)?.strip_suffix(quote))?;

    (!opened.ends_with('\\')).then_some(quote)
}

/// The full address or range `value` starts with, when `quote` closes it. It ends
/// at the first quote or escape, and a value begins after one, so no two
/// of a text are read over the same part of it, however hostile.
fn range_in(value: &str, quote: &str) -> Option<AddressRange> {
    let (address, rest) = value.split_at_checked(value.find(['"', '\\'])?)?;
    if !rest.starts_with(quote) {
        return None;
    }

    range(address)
}

#[cfg(test)]
mod tests;
