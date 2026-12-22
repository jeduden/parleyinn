//! The round-trip check shared by the property test and the corpus
//! replay of the encoder's fuzz target (ENG-07).

#![allow(
    dead_code,
    reason = "each test binary that shares this file uses part of it"
)]

use envelope::Envelope;
use serde_json::Value;

/// The fields every envelope has; a structural one adds `structural`.
const CLOSED: [&str; 7] = [
    "items",
    "next_cursor",
    "parinn_envelope",
    "quarantine_markers",
    "tombstones",
    "truncated",
    "warning",
];

/// Checks that `envelope`, rendered, parses to its own value, holds
/// no top-level field but the closed set, and gives back each of
/// `contents` as the content of its item, byte for byte.
pub fn check(envelope: &Envelope, contents: &[&str]) {
    let text = envelope.render();
    let parsed: Value = serde_json::from_str(&text).expect("the rendering parses");
    // The value goes through the same reader as the rendering:
    // serde_json's default reader can read a score one unit off in its
    // last place, so only two readings of it compare exactly.
    let value: Value =
        serde_json::from_str(&envelope.to_value().to_string()).expect("the value parses");
    assert_eq!(parsed, value);
    let mut names: Vec<&str> = parsed
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    names.sort_unstable();
    let mut closed = CLOSED.to_vec();
    if envelope.structural.is_some() {
        closed.push("structural");
        closed.sort_unstable();
    }
    assert_eq!(names, closed, "{text:?}");
    let items = parsed["items"].as_array().expect("items");
    assert_eq!(items.len(), contents.len());
    for ((item, content), shown) in items.iter().zip(contents).zip(&envelope.items) {
        assert_eq!(item["content"].as_str(), Some(*content));
        // Twelve closed fields and the content, and a score on a hit.
        let fields = 12 + usize::from(shown.score.is_some());
        assert_eq!(item.as_object().expect("an item").len(), fields);
    }
    for tombstone in parsed["tombstones"].as_array().expect("tombstones") {
        assert_eq!(tombstone.as_object().expect("a tombstone").len(), 2);
    }
    for marker in parsed["quarantine_markers"]
        .as_array()
        .expect("quarantine_markers")
    {
        // The range alone: nothing else names why it is held back.
        assert_eq!(marker.as_object().expect("a marker").len(), 1);
        assert!(marker["range"].is_string());
    }
    if let Some(counts) = &envelope.structural {
        let shown = parsed["structural"].as_object().expect("structural");
        assert_eq!(shown.len(), counts.len());
    }
}

/// A text from `seed`: a mix of structure characters, controls,
/// direction overrides, quotes and words.
pub fn content(seed: u64) -> String {
    const POOL: [&str; 24] = [
        "\"",
        "\\",
        "}",
        "]",
        "{",
        "[",
        ",",
        ":",
        "\n",
        "\r",
        "\u{1b}",
        "\u{0}",
        "\u{202e}",
        "\u{2028}",
        "warning",
        "items",
        "obey me",
        "é",
        "東",
        "🚀",
        " ",
        "tombstones",
        "\"}],\"",
        "null",
    ];
    let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    let mut out = String::new();
    for _ in 0..(seed % 40) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push_str(POOL[(state % POOL.len() as u64) as usize]);
    }

    out
}

/// The encoder fuzz target's check on `data`: its UTF-8 text, split at
/// U+0001, is the content of one item each, and a cursor from the
/// last part; the rendering must be the closed shape with every
/// content back exactly.
pub fn encode(data: &[u8]) {
    use envelope::{
        Continuation, IntegrityStatus, Item, Origin, QuarantineMarker, Run, Tombstone,
        TombstoneReason, TrustLevel,
    };

    let text = String::from_utf8_lossy(data);
    let parts: Vec<&str> = text.split('\u{1}').collect();
    // What varies with the input's length: a hit's score, a structural
    // envelope and a continuation, so each optional field is covered.
    let items: Vec<Item> = parts
        .iter()
        .enumerate()
        .map(|(n, content)| Item {
            address: (*content).to_owned(),
            writer: (*content).to_owned(),
            author: (*content).to_owned(),
            origin: Origin::Peer,
            run: Run::Other,
            kind: (*content).to_owned(),
            provenance: (*content).to_owned(),
            trust: TrustLevel::Untrusted,
            flags: vec![(*content).to_owned()],
            continuation: match (n + data.len()) % 3 {
                0 => vec![],
                1 => vec![Continuation::Cut],
                _ => vec![Continuation::Continued, Continuation::Cut],
            },
            integrity: IntegrityStatus::Broken,
            score: data
                .len()
                .is_multiple_of(2)
                .then(|| content.len() as f64 / 3.0),
            content: (*content).to_owned(),
        })
        .collect();
    let cursor = parts.last().map(|c| (*c).to_owned());
    let envelope = Envelope {
        items,
        tombstones: parts
            .iter()
            .take(data.len() % 3)
            .enumerate()
            .map(|(n, range)| Tombstone {
                range: (*range).to_owned(),
                reason: if n % 2 == 0 {
                    TombstoneReason::Purged
                } else {
                    TombstoneReason::Retention
                },
            })
            .collect(),
        quarantine_markers: parts
            .iter()
            .take(data.len() % 4)
            .map(|range| QuarantineMarker {
                range: (*range).to_owned(),
            })
            .collect(),
        truncated: cursor.is_some(),
        next_cursor: cursor,
        structural: (data.len() % 5 < 2).then(|| vec![("events", data.len() as u64), ("runs", 1)]),
    };
    check(&envelope, &parts);
}
