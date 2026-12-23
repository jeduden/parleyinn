use super::*;

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn a_digest_is_the_sha_256_of_its_bytes_in_hex() {
    assert_eq!(Digest::of(b"abc").to_string(), ABC);
}

#[test]
fn hex_parses_back_to_its_digest() {
    assert_eq!(Digest::from_hex(ABC), Some(Digest::of(b"abc")));
}

#[test]
fn text_that_is_no_digest_does_not_parse() {
    for text in ["", "ab", &ABC.to_uppercase(), &ABC.replace('b', "g")] {
        assert_eq!(Digest::from_hex(text), None, "{text}");
    }
}

#[test]
fn serde_writes_and_reads_the_hex() {
    let json = serde_json::to_string(&Digest::of(b"abc")).unwrap();
    assert_eq!(json, format!("\"{ABC}\""));
    assert_eq!(
        serde_json::from_str::<Digest>(&json).unwrap(),
        Digest::of(b"abc")
    );
    assert!(serde_json::from_str::<Digest>("\"zz\"").is_err());
}
