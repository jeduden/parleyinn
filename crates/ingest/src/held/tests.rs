use std::io::Cursor;

use record::id::{Address, Seq, WriterId};
use serde_json::json;

use super::*;

fn address() -> Address {
    Address::new(WriterId::derive(&[1; 32]), Seq::FIRST)
}

fn payload(encoded: &str) -> HeldContent {
    HeldContent::Payload {
        size: encoded.len() as u64,
        bytes: Box::new(Cursor::new(encoded.as_bytes().to_vec())),
    }
}

fn read(content: HeldContent, longest: usize) -> Result<Option<Text>, StoreError> {
    text(address(), content, longest)
}

#[test]
fn a_held_line_is_its_text_and_a_long_one_what_it_is_compared_by() {
    let line = format!("{{\"a\":\"{}\\n\"}}", "é".repeat(5000));
    let encoded = record::canonical::encode(&json!({"line": 1, "text": line})).unwrap();

    let whole = read(payload(&encoded), 1 << 20).unwrap().unwrap();
    let inline = read(HeldContent::Inline(encoded.clone()), 0)
        .unwrap()
        .unwrap();
    let long = read(payload(&encoded), 100).unwrap().unwrap();

    assert_eq!(
        (whole.text.as_str(), whole.skeletal),
        (line.as_str(), false)
    );
    assert_eq!(whole, inline);
    assert!(long.skeletal);
    assert_eq!(
        whole.comparable().unwrap(),
        long.clone().comparable().unwrap()
    );
    assert_eq!(read(HeldContent::Erased, 0).unwrap(), None);
}

#[test]
fn a_held_content_that_does_not_read_is_refused() {
    let cut = r#"{"line":1,"text":"abc"#;
    let none = r#"{"line":1}"#;
    let bad = r#"{"line":1,"text":"\q"}"#;

    for encoded in [cut, none, bad] {
        assert!(read(payload(encoded), 0).is_err(), "{encoded}");
        assert!(read(payload(encoded), 1 << 20).is_err() || encoded == none);
    }
    assert!(matches!(
        read(HeldContent::Inline("{".to_owned()), 0),
        Err(StoreError::Corrupt { .. })
    ));
}
