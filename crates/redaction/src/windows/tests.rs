use std::io::Cursor;

use super::*;

/// The text of every window of the piece of `line` from `start`.
fn read(windows: &mut Windows<'_, Cursor<Vec<u8>>>) -> Result<String, Halt> {
    let mut text = Vec::new();
    for k in 0.. {
        let window = windows.window(k)?;
        assert!(window.base <= text.len() as u64);
        text.extend_from_slice(window.part((text.len() as u64, u64::MAX)));
        assert_eq!(window.past(), text.len() as u64);
        if window.end {
            break;
        }
    }

    Ok(String::from_utf8(text).unwrap())
}

fn source(line: &str) -> Cursor<Vec<u8>> {
    Cursor::new(line.as_bytes().to_vec())
}

#[test]
fn an_edge_is_past_a_literal_s_closing_quote_and_before_the_next_s_opening_one() {
    let mut literal = Edge::new(true);
    assert_eq!(literal.within(b"\"a\\"), (3, false));
    assert_eq!(literal.within(b"\"b\" c"), (3, true));

    let mut between = Edge::new(false);
    assert_eq!(between.within(b": 1, "), (5, false));
    assert_eq!(between.within(b" \"a"), (1, true));
}

#[test]
fn a_literal_is_read_decoded_or_as_it_stands_window_by_window() {
    let body = "ab\\n\\u0041 ".repeat(20);
    let line = format!("[\"{body}\",1]");
    let mut source = source(&line);
    let mut windows = Windows::new(&mut source, true, 1, 1);

    assert!(windows.decoded());
    assert_eq!(read(&mut windows).unwrap(), "ab\nA ".repeat(20));
    assert_eq!(windows.past().unwrap(), line.len() as u64 - 3);

    windows.as_it_stands();
    assert!(!windows.decoded());
    assert_eq!(windows.past().unwrap(), line.len() as u64 - 3);
    assert_eq!(read(&mut windows).unwrap(), format!("\"{body}\""));
}

#[test]
fn a_stretch_between_two_literals_ends_before_the_next() {
    let line = format!("{}\"a\"", "1, ".repeat(40));
    let mut source = source(&line);
    let mut windows = Windows::new(&mut source, false, 0, 40);

    assert_eq!(read(&mut windows).unwrap(), "1, ".repeat(40));
}

#[test]
fn a_literal_left_open_or_not_json_does_not_decode() {
    for line in [format!("\"{}", "a".repeat(100)), "\"a\\q\"".to_owned()] {
        let mut source = source(&line);
        let mut windows = Windows::new(&mut source, true, 0, 40);

        assert!(matches!(read(&mut windows), Err(Halt::NotJson)), "{line}");
        windows.as_it_stands();
        assert_eq!(read(&mut windows).unwrap(), line);
    }
}

#[test]
fn a_place_is_held_by_the_last_window_with_what_stands_before_it() {
    let line = "x".repeat(200);
    let mut source = source(&line);
    let mut windows = Windows::new(&mut source, false, 0, 40);
    read(&mut windows).unwrap();

    for at in 0..200 {
        let k = windows.holding(at, 0);
        let window = windows.window(k).unwrap();
        assert_eq!(window.base, windows.base(k));
        assert!(window.base <= at.saturating_sub(CONTEXT as u64));
        assert!(at < window.past());
    }
    // A text of its own is read from where it starts.
    let k = windows.holding(100, 100);
    assert!(windows.base(k) <= 100 && windows.base(k + 1) > 100);
}

#[test]
fn a_piece_is_read_to_its_end_for_its_length() {
    let line = format!("[\"{}\",1]", "\\u0041é".repeat(30));
    let mut source = source(&line);
    let mut windows = Windows::new(&mut source, true, 1, 40);

    assert_eq!(windows.length().unwrap(), 90);
    assert_eq!(windows.past().unwrap(), line.len() as u64 - 3);

    windows.as_it_stands();
    assert_eq!(windows.length().unwrap(), line.len() as u64 - 4);
    assert_eq!(windows.past().unwrap(), line.len() as u64 - 3);
}

#[test]
fn a_window_holds_what_of_a_part_lies_in_it() {
    let window = Window {
        bytes: b"0123456789".to_vec(),
        base: 10,
        end: false,
    };

    for (part, held) in [
        ((12, 15), "234"),
        ((5, 12), "01"),
        ((18, 100), "89"),
        ((20, 100), ""),
        ((30, 100), ""),
        ((2, 10), ""),
        ((2, 5), ""),
    ] {
        assert_eq!(window.part(part), held.as_bytes(), "{part:?}");
    }
}

#[test]
fn a_window_shows_a_part_as_a_text_of_its_own() {
    let window = Window {
        bytes: b"0123456789".to_vec(),
        base: 10,
        end: false,
    };

    let part = window.view((12, 15));
    assert_eq!((part.bytes, part.base, part.end), (&b"234"[..], 0, true));
    let part = window.view((5, 100));
    assert_eq!((part.bytes.len(), part.base, part.end), (10, 5, false));
}

#[test]
fn a_piece_is_copied_byte_for_byte() {
    let line = format!("1,\"{}\",2", "\\u0041".repeat(30));
    let mut source = source(&line);
    let mut windows = Windows::new(&mut source, true, 2, 40);
    let mut out = Vec::new();

    windows
        .copy(|part| {
            out.extend_from_slice(part);
            Ok(())
        })
        .unwrap();

    assert_eq!(out, line.as_bytes()[2..line.len() - 2]);
    let failed = windows.copy(|_| Err(io::Error::other("full")));
    assert!(matches!(failed, Err(StreamError::Write(_))));
}

/// A source that cannot be sought, or else not read.
struct Broken {
    sought: bool,
}

impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("read"))
    }
}

impl Seek for Broken {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        if self.sought {
            Ok(0)
        } else {
            Err(io::Error::other("seek"))
        }
    }
}

#[test]
fn a_source_that_cannot_be_sought_or_read_is_an_error_never_an_end() {
    for (sought, why) in [(false, "seek"), (true, "read")] {
        let mut source = Broken { sought };
        let mut windows = Windows::new(&mut source, false, 0, 40);

        let Err(Halt::Failed(StreamError::Read(window))) = windows.window(0) else {
            panic!("a window was read");
        };
        // The piece was read to its end before it is copied.
        windows.ends = Some((4, 4));
        let Err(StreamError::Read(copy)) = windows.copy(|_| Ok(())) else {
            panic!("a piece was copied");
        };

        assert_eq!(
            (window.to_string(), copy.to_string()),
            (why.into(), why.into())
        );
    }
}
