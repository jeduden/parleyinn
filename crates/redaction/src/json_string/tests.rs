use super::*;

/// What the decoder makes of the literal `body` closed by a quote, fed
/// `step` bytes at a time.
fn decoded(body: &str, step: usize) -> Option<String> {
    let literal = format!("{body}\"");
    let mut decoder = StringDecoder::default();
    let mut out = Vec::new();
    let mut taken = 0;
    for piece in literal.as_bytes().chunks(step) {
        match decoder.feed(piece, &mut out) {
            Fed::More => taken += piece.len(),
            Fed::Closed(n) => {
                assert_eq!(taken + n, literal.len(), "{body}");
                return String::from_utf8(out).ok();
            }
            Fed::Invalid => return None,
        }
    }

    None
}

#[test]
fn a_string_decodes_as_serde_json_decodes_it_whatever_the_pieces() {
    let bodies = [
        "",
        "plain é 😀",
        r#"\" \\ \/ \b \f \n \r \t"#,
        r"\u0041\u00e9\ud83d\ude00",
        r"\uD83D\uDE00 upper",
        r"\ud800",
        r"\ud800x",
        r"\ud800\n",
        r"\ud800\u0041",
        r"\udc00",
        r"\q",
        r"\u12g4",
        "a\tb",
        "a\u{1}b",
    ];
    for body in bodies {
        let serde = serde_json::from_str::<String>(&format!("\"{body}\"")).ok();
        for step in 1..8 {
            assert_eq!(decoded(body, step), serde, "{body:?} by {step}");
        }
    }
}

#[test]
fn an_open_string_stays_open() {
    let mut out = Vec::new();

    assert_eq!(StringDecoder::default().feed(b"abc\\", &mut out), Fed::More);
    assert_eq!(out, b"abc");
}
