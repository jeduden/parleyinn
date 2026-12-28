use super::*;
use testkit::TempDir;

#[test]
fn every_terminated_line_is_consumable_with_the_bytes_it_spans() {
    let got = lines("a\n\nbc\n");

    assert_eq!(
        got,
        [
            Line {
                text: "a",
                offset: 0,
                end: 2,
                long: None
            },
            Line {
                text: "",
                offset: 2,
                end: 3,
                long: None
            },
            Line {
                text: "bc",
                offset: 3,
                end: 6,
                long: None
            },
        ]
    );
    assert!(lines("").is_empty());
}

#[test]
fn a_last_line_without_its_newline_waits_unless_it_parses() {
    assert_eq!(lines("a\n{\"type\": \"assist").len(), 1);
    let parsed = lines("a\n{\"x\":1}");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[1].text, "{\"x\":1}");
    assert_eq!(parsed[1].end, 9);
}

#[test]
fn a_regular_file_is_opened_and_a_missing_one_is_not() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "x\n").unwrap();

    let mut held = String::new();
    regular_file(&path)
        .unwrap()
        .read_to_string(&mut held)
        .unwrap();
    assert_eq!(held, "x\n");
    assert_eq!(
        regular_file(&dir.path().join("none")).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn a_directory_or_link_is_refused_before_it_is_opened() {
    let dir = TempDir::new().unwrap();

    let err = regular_file(dir.path()).unwrap_err();
    assert_eq!(err.to_string(), "not a regular file");

    #[cfg(unix)]
    {
        let target = dir.path().join("t.jsonl");
        std::fs::write(&target, "x\n").unwrap();
        let link = dir.path().join("link.jsonl");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            regular_file(&link).unwrap_err().to_string(),
            "not a regular file"
        );
    }
}

/// Makes a FIFO at `path` with `mkfifo`, which std cannot, waiting for
/// it up to a deadline (ENG-03).
#[cfg(unix)]
#[expect(
    clippy::disallowed_types,
    reason = "a test makes a FIFO with mkfifo; the core starts no program"
)]
fn mkfifo(path: &Path) {
    let mut child = std::process::Command::new("mkfifo")
        .arg(path)
        .spawn()
        .unwrap();
    let deadline = std::time::Duration::from_secs(10);
    let mut waited = std::time::Duration::ZERO;
    while child.try_wait().unwrap().is_none() {
        assert!(waited < deadline, "mkfifo did not exit");
        std::thread::sleep(std::time::Duration::from_millis(10));
        waited += std::time::Duration::from_millis(10);
    }
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn a_fifo_is_refused_without_blocking() {
    let dir = TempDir::new().unwrap();
    let fifo = dir.path().join("fifo.jsonl");
    mkfifo(&fifo);

    assert_eq!(
        regular_file(&fifo).unwrap_err().to_string(),
        "not a regular file"
    );
    // Opened anyway, as a swap after the look would open it, it does not
    // wait for a writer.
    assert!(open(&fifo).is_ok());
}

#[test]
fn a_file_swapped_between_the_look_and_the_open_is_refused() {
    let dir = TempDir::new().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::write(&a, "x").unwrap();
    std::fs::write(&b, "yy").unwrap();
    let looked = std::fs::symlink_metadata(&a).unwrap();

    let err = same_file(&looked, &std::fs::metadata(&b).unwrap()).unwrap_err();

    assert_eq!(err.to_string(), "the file changed while it was opened");
    assert!(same_file(&looked, &std::fs::metadata(&a).unwrap()).is_ok());
    let not_a_file = std::fs::metadata(dir.path()).unwrap();
    assert!(same_file(&not_a_file, &not_a_file).is_err());
}

#[test]
fn a_regular_file_opens_and_anything_else_is_refused() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "x\n").unwrap();
    let mut read = String::new();

    regular_file(&path)
        .unwrap()
        .read_to_string(&mut read)
        .unwrap();

    assert_eq!(read, "x\n");
    assert_eq!(
        regular_file(dir.path()).unwrap_err().to_string(),
        "not a regular file"
    );
    #[cfg(unix)]
    {
        let fifo = dir.path().join("fifo");
        mkfifo(&fifo);
        assert_eq!(
            regular_file(&fifo).unwrap_err().to_string(),
            "not a regular file"
        );
    }
}

fn cut(text: &str, limit: usize) -> Vec<(u64, String)> {
    Windows::new(text.as_bytes(), 0, limit)
        .map(|w| match w.unwrap() {
            Piece::Lines(w) => (w.offset, String::from_utf8(w.bytes).unwrap()),
            Piece::Long(l) => (l.offset, format!("long {}", l.length)),
        })
        .collect()
}

fn owned(windows: &[(u64, &str)]) -> Vec<(u64, String)> {
    windows.iter().map(|(o, t)| (*o, (*t).to_owned())).collect()
}

#[test]
fn a_window_holds_the_whole_lines_that_fit_its_limit() {
    assert_eq!(
        cut("ab\ncd\nef\ng", 6),
        owned(&[(0, "ab\ncd\n"), (6, "ef\ng")])
    );
    assert_eq!(cut("ab\ncd\n", 0), owned(&[(0, "ab\n"), (3, "cd\n")]));
    // Each line past the first is kept for the window after.
    assert_eq!(
        cut("ab\ncd\nef", 4),
        owned(&[(0, "ab\n"), (3, "cd\n"), (6, "ef")])
    );
    assert!(cut("", 6).is_empty());
}

#[test]
fn a_line_as_long_as_the_window_is_held_and_one_a_byte_longer_is_long() {
    assert_eq!(cut("abc\n", 4), owned(&[(0, "abc\n")]));
    assert_eq!(cut("abcd\n", 4), owned(&[(0, "long 5")]));
}

#[test]
fn a_line_longer_than_the_window_is_the_range_it_spans() {
    assert_eq!(
        cut("a\nbcdefgh\ni\n", 4),
        owned(&[(0, "a\n"), (2, "long 8"), (10, "i\n")])
    );
    let got: Vec<Piece> = Windows::new(BufReader::with_capacity(2, &b"abcdefg"[..]), 5, 3)
        .collect::<io::Result<_>>()
        .unwrap();

    let long = Long {
        offset: 5,
        length: 7,
        digest: Digest::of(&[b"abcdefg"]),
        terminated: false,
    };
    assert_eq!(got, [Piece::Long(long)]);
    assert_eq!(long.text_length(), 7);
}

#[test]
fn a_range_of_a_file_reads_and_seeks_as_its_own() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t");
    std::fs::write(&path, "0123456789").unwrap();
    let mut range = range(&path, 2, 5).unwrap();
    let mut read = String::new();

    range.read_to_string(&mut read).unwrap();
    assert_eq!(read, "23456");
    for (to, at, rest) in [
        (SeekFrom::Start(1), 1, "3456"),
        (SeekFrom::End(-2), 3, "56"),
        (SeekFrom::Current(-5), 0, "23456"),
    ] {
        assert_eq!(range.seek(to).unwrap(), at);
        read.clear();
        range.read_to_string(&mut read).unwrap();
        assert_eq!(read, rest);
    }
    for to in [SeekFrom::Current(-9), SeekFrom::Start(u64::MAX)] {
        let refused = range.seek(to).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
    }
}

#[test]
fn each_line_is_handed_over_and_a_long_one_as_its_skeleton() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t");
    let long = format!("{{\"a\":\"{}\"}}", "x".repeat(WINDOW_BYTES));
    std::fs::write(&path, format!("{{\"b\":1}}\n{long}\n")).unwrap();
    let mut got = Vec::new();

    each_line(&path, 0, u64::MAX, &mut |text, _| {
        got.push(text.to_owned());
        true
    })
    .unwrap();

    assert_eq!(got[0], "{\"b\":1}\n");
    assert!(got[1].len() < 10_000 && got[1].starts_with("{\"a\":\"xxx"));
}

#[test]
fn each_long_line_with_no_skeleton_is_handed_over_empty_and_counted() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t");
    let pad = "x".repeat(WINDOW_BYTES);
    // Two long lines are no JSON. The long one that is and the short one
    // that is not are not counted.
    let text = format!("{pad}x\n{{\"a\":\"{pad}\"}}\nno json\n{pad}x\n");
    std::fs::write(&path, text).unwrap();
    let mut empty = Vec::new();

    let unread = each_line(&path, 0, u64::MAX, &mut |text, _| {
        empty.push(text.is_empty());
        true
    })
    .unwrap();

    assert_eq!(unread, 2);
    assert_eq!(empty, [true, false, false, true]);
}

#[test]
fn lines_are_handed_over_until_no_more_are_wanted_and_go_on_past_the_last() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t");
    let long = "x".repeat(WINDOW_BYTES + 1);
    std::fs::write(&path, format!("a\n{long}\nb\n{long}\n")).unwrap();
    // Where each line starts, and how many long ones had no skeleton.
    let (mut starts, mut unread, mut from) = (Vec::new(), Vec::new(), 0);

    for _ in 0..4 {
        starts.push(from);
        let read = each_line(&path, from, u64::MAX, &mut |_, end| {
            from = end;
            false
        });
        unread.push(read.unwrap());
    }

    let past = long.len() as u64 + 1;
    assert_eq!(starts, [0, 2, 2 + past, 4 + past]);
    assert_eq!((unread, from), (vec![0, 1, 0, 1], 4 + 2 * past));
}

#[test]
fn a_window_s_lines_are_numbered_from_where_it_starts() {
    let got = lines_at("ab\n", 10);

    assert_eq!((got[0].offset, got[0].end), (10, 13));
}

#[test]
fn a_range_of_a_transcript_is_read_in_windows() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t");
    std::fs::write(&path, "ab\ncd\nef\n").unwrap();

    let got: Vec<Piece> = windows(&path, 3, 6, 100)
        .unwrap()
        .collect::<io::Result<_>>()
        .unwrap();

    assert_eq!(
        got,
        [Piece::Lines(Window {
            offset: 3,
            bytes: b"cd\n".to_vec()
        })]
    );
    assert!(windows(&dir.path().join("none"), 0, 1, 1).is_err());
}

#[test]
fn complete_lines_end_at_the_last_line_break_or_the_limit() {
    let bytes: &[u8] = b"{\"a\":1}\n{\"b\":2}\n{\"c\":";
    let end =
        |bytes: &[u8], limit| complete_end_of(BufReader::with_capacity(3, bytes), limit).unwrap();

    assert_eq!(end(bytes, None), 16);
    assert_eq!(end(bytes, Some(1)), 8);
    assert_eq!(end(bytes, Some(5)), 16);
    assert_eq!(end(bytes, Some(0)), 0);
    assert_eq!(end(b"{\"c\":", None), 0);
}

#[test]
fn a_transcript_s_prefix_hashes_as_its_bytes_do() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t");
    std::fs::write(&path, "abcdef").unwrap();
    let spans = [Span {
        offset: 1,
        length: 2,
    }];

    let got = prefix_digest(&path, 4, &spans, &|| false).unwrap();

    assert_eq!(got, store::source::prefix_digest(b"abcdef", 4, &spans));
    assert_eq!(prefix_digest(&path, 7, &[], &|| false).unwrap(), None);
    let both = prefix_digests(&path, 4, [&[], &spans]).unwrap().unwrap();
    assert_eq!(
        both,
        [
            prefix_digest(&path, 4, &[], &|| false).unwrap().unwrap(),
            got.unwrap()
        ]
    );
    assert!(prefix_digest(&dir.path().join("none"), 0, &[], &|| false).is_err());
}

/// A source that grows after a read found its end: each chunk is one
/// read, an empty one an end found.
struct Growing(Vec<&'static [u8]>);

impl Read for Growing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0.is_empty() {
            return Ok(0);
        }
        let chunk = self.0.remove(0);
        buf[..chunk.len()].copy_from_slice(chunk);
        Ok(chunk.len())
    }
}

#[test]
fn the_windows_end_where_the_source_first_ended() {
    let source = Growing(vec![b"a\n", b"b", b"", b"c\n", b"d\n"]);

    let held = |piece: io::Result<Piece>| match piece.unwrap() {
        Piece::Lines(window) => window.bytes,
        Piece::Long(long) => panic!("{long:?}"),
    };

    let bytes: Vec<Vec<u8>> = Windows::new(BufReader::new(source), 0, 2)
        .map(held)
        .collect();
    assert_eq!(bytes, [b"a\n".to_vec(), b"b".to_vec()]);

    let source = Growing(vec![b"a\n", b"", b"c\n"]);
    let first: Vec<Vec<u8>> = Windows::new(BufReader::new(source), 0, 9)
        .map(held)
        .collect();
    assert_eq!(first, [b"a\n".to_vec()]);
}

#[test]
fn the_last_line_break_is_found_from_the_end_however_far_back() {
    for (head, tail) in [(0, 0), (3, 5), (BUFFER_BYTES, BUFFER_BYTES * 2 + 1)] {
        let mut bytes = vec![b'a'; head];
        bytes.push(b'\n');
        bytes.resize(head + 1 + tail, b'b');
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("t");
        std::fs::write(&path, &bytes).unwrap();

        assert_eq!(complete_end(&path, None).unwrap(), head as u64 + 1);
        assert_eq!(complete_end(&path, Some(9)).unwrap(), head as u64 + 1);
        std::fs::write(&path, &bytes[..head]).unwrap();
        assert_eq!(complete_end(&path, None).unwrap(), 0);
    }
}

/// A reader that gives its text and then fails.
struct Breaking(&'static str);

impl Read for Breaking {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0.is_empty() {
            return Err(io::Error::other("broken"));
        }
        let text = std::mem::take(&mut self.0);
        buf[..text.len()].copy_from_slice(text.as_bytes());
        Ok(text.len())
    }
}

#[test]
fn a_read_that_fails_is_an_error_never_an_early_end() {
    let lines = complete_end_of(BufReader::new(Breaking("a\n")), None);
    assert_eq!(lines.unwrap_err().to_string(), "broken");

    // Past a line, past one held already, and inside a line held or long.
    for (text, limit) in [("a\n", 0), ("a\n", 8), ("a\nb", 8), ("b", 8), ("bcd", 1)] {
        let windows = Windows::new(BufReader::new(Breaking(text)), 0, limit);
        let read: io::Result<Vec<_>> = windows.collect();

        assert_eq!(read.unwrap_err().to_string(), "broken", "{text:?} {limit}");
    }
}
