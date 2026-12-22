use super::*;
use crate::commitment::Commitment;
use crate::digest::RecordDigest;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

fn header() -> EventHeader {
    let (a, b, c) = (writer(1), writer(2), writer(3));
    let mut heads = vec![
        SeenHead::new(Address::new(c, seq(4)), RecordDigest::of(&[b"c4"])),
        SeenHead::new(Address::new(b, seq(2)), RecordDigest::of(&[b"b2"])),
    ];
    if b > c {
        heads.reverse();
    }
    EventHeader {
        address: Address::new(a, seq(5)),
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        prev_hash: RecordDigest::of(&[b"a4"]),
        heads,
        commitment: Commitment::from_digest(RecordDigest::of(&[b"content"])),
    }
}

#[test]
fn the_header_holds_exactly_its_field_set_with_heads_ordered_by_writer() {
    let h = header();
    let mut heads = h.heads.clone();
    heads.sort_by_key(|s| s.address.writer);

    let want = serde_json::json!({
        "address": {"writer": writer(1).to_string(), "seq": 5},
        "kind": "unparsed_line",
        "provenance": "unparsed",
        "prev_hash": h.prev_hash.to_string(),
        "heads": heads.iter().map(|s| serde_json::json!({
            "writer": s.address.writer.to_string(),
            "seq": s.address.seq.get(),
            "head": s.head.to_string(),
        })).collect::<Vec<_>>(),
        "commitment": h.commitment.to_string(),
    });
    assert_eq!(h.to_value(), want);
    assert_eq!(
        FIELD_SET,
        "address{writer,seq},kind,provenance,prev_hash,heads[{writer,seq,head}],commitment"
    );
}

#[test]
fn the_encoding_name_records_both_hashes() {
    assert_eq!(ENCODING, "rfc8785+sha384+hmac-sha384/4");
}

#[test]
fn the_hash_covers_prev_hash_then_the_canonical_header() {
    let mut h = header();
    h.provenance = Provenance::ToolResult("q\"\u{1}é".into());
    let canonical = crate::canonical::encode(&h.to_value()).unwrap();

    assert_eq!(h.canonical(), canonical);
    assert_eq!(
        h.hash(),
        RecordDigest::of(&[h.prev_hash.as_bytes(), canonical.as_bytes()])
    );
}

#[test]
fn changing_any_field_changes_the_hash() {
    let base = header().hash();
    let mut changed = Vec::new();
    let mut h = header();
    h.address.seq = seq(6);
    changed.push(h);
    let mut h = header();
    h.kind = EventKind::KeyEvent;
    changed.push(h);
    let mut h = header();
    h.provenance = Provenance::Structural;
    changed.push(h);
    let mut h = header();
    h.prev_hash = RecordDigest::ZERO;
    changed.push(h);
    let mut h = header();
    h.heads.pop();
    changed.push(h);
    let mut h = header();
    h.commitment = Commitment::from_digest(RecordDigest::of(&[b"other"]));
    changed.push(h);

    for h in changed {
        assert_ne!(h.hash(), base, "{h:?}");
    }
}

#[test]
fn a_fixed_header_encodes_and_hashes_to_its_golden_values() {
    // The canonical text is written out by hand, and the hash was
    // computed outside this code (Python's hashlib over prev_hash's
    // bytes then the text), so neither rests on the encoder under test.
    let hex = |c: char| c.to_string().repeat(64);
    let digest = |c: char| format!("sha384:{}", c.to_string().repeat(96));
    let commitment = digest('e');
    let h = EventHeader {
        address: Address::new(WriterId::parse(&hex('a')).unwrap(), seq(5)),
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        prev_hash: RecordDigest::from_text(&digest('b')).unwrap(),
        heads: vec![SeenHead::new(
            Address::new(WriterId::parse(&hex('c')).unwrap(), seq(2)),
            RecordDigest::from_text(&digest('d')).unwrap(),
        )],
        commitment: Commitment::from_text(&commitment).unwrap(),
    };
    let want = format!(
        "{{\"address\":{{\"seq\":5,\"writer\":\"{a}\"}},\"commitment\":\"{e}\",\"heads\":[{{\"head\":\"{d}\",\"seq\":2,\"writer\":\"{c}\"}}],\"kind\":\"unparsed_line\",\"prev_hash\":\"{b}\",\"provenance\":\"unparsed\"}}",
        a = hex('a'),
        b = digest('b'),
        c = hex('c'),
        d = digest('d'),
        e = commitment,
    );

    assert_eq!(h.canonical(), want);
    assert_eq!(
        h.hash().to_string(),
        "sha384:d616aa00e3ff8d15be371384a4aa6fabb3dbb924066cbbc1aee7706a1cd8282891eec3956849eb76b0ca2eddd1d13d5e"
    );
}
