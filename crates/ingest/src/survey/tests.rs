use super::*;
use testkit::TempDir;

fn read_again(survey: &Survey) -> Result<Vec<(u64, String)>, IngestError> {
    let lines = |chunk: Chunk| {
        chunk
            .lines()
            .iter()
            .map(|l| (l.offset, l.text.to_owned()))
            .collect::<Vec<_>>()
    };
    let chunks: Result<Vec<_>, _> = survey.windows()?.map(|c| c.map(lines)).collect();

    chunks.map(|c| c.concat())
}

fn surveyed(dir: &TempDir, text: &str, limit: usize) -> Survey {
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, text).unwrap();
    Survey::of(&path, limit, u64::MAX, &|| false).unwrap()
}

#[test]
fn a_survey_counts_the_lines_and_learns_from_every_window() {
    let dir = TempDir::new().unwrap();
    let context =
        r#"{"attachment":{"type":"session_context","context":{"userEmail":"a@b.example"}}}"#;
    let text = format!("x\ny\n{context}\n{{\"half");

    let survey = surveyed(&dir, &text, 2);

    assert_eq!((survey.len, survey.lines), (text.len() as u64, 3));
    assert!(!survey.identifiers.is_empty());
    assert_eq!(
        survey.last_of_run.values().copied().collect::<Vec<_>>(),
        [4]
    );
}

#[test]
fn a_later_pass_reads_what_the_survey_read_and_not_what_grew_since() {
    let dir = TempDir::new().unwrap();
    let survey = surveyed(&dir, "a\nb\n", 2);
    std::fs::write(survey.path(), "a\nb\nc\n").unwrap();

    assert_eq!(
        read_again(&survey).unwrap(),
        [(0, "a".to_owned()), (2, "b".to_owned())]
    );
}

#[test]
fn a_source_rewritten_or_shortened_since_the_survey_is_refused() {
    let dir = TempDir::new().unwrap();
    let survey = surveyed(&dir, "a\nb\n", 2);
    for text in ["a\nX\n", "a\n"] {
        std::fs::write(survey.path(), text).unwrap();

        let err = read_again(&survey).unwrap_err();

        assert!(matches!(err, IngestError::Changed { .. }), "{err}");
        assert!(err.position_moved());
    }
    std::fs::remove_file(survey.path()).unwrap();
    assert!(matches!(read_again(&survey), Err(IngestError::Read { .. })));
}

#[test]
fn a_long_line_rewritten_or_shortened_since_the_survey_is_refused() {
    let dir = TempDir::new().unwrap();
    let survey = surveyed(&dir, "x\n{\"a\":\"0123456789\"}\n", 4);
    for text in ["x\n{\"a\":\"0123456780\"}\n", "x\n{\"a\":\"01234567\"}\n"] {
        std::fs::write(survey.path(), text).unwrap();

        let err = read_again(&survey).unwrap_err();

        assert!(matches!(err, IngestError::Changed { .. }), "{err}");
    }
}

#[test]
fn a_window_that_is_not_utf8_fails_the_survey() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, [b'a', b'\n', 0xff, b'\n']).unwrap();

    assert!(matches!(
        Survey::of(&path, 2, u64::MAX, &|| false),
        Err(IngestError::NotUtf8(_))
    ));
}

#[test]
fn a_window_a_later_pass_cannot_read_fails_as_a_read() {
    let dir = TempDir::new().unwrap();
    let survey = surveyed(&dir, "a\n", 2);
    let broken = std::io::Error::other("broken disk");

    let err = survey
        .again(Some(Err(broken)), &Digest::of(&[b"a\n"]))
        .map(|_| ())
        .unwrap_err();

    assert!(matches!(err, IngestError::Read { .. }), "{err}");
}

/// The chunks of a source whose second line is too long for a window.
fn long_line(dir: &TempDir, tail: &str) -> (Survey, Vec<Chunk>) {
    let survey = surveyed(dir, &format!("x\n{{\"a\":\"0123456789\"}}{tail}"), 4);
    let chunks = survey.windows().unwrap().map(Result::unwrap).collect();

    (survey, chunks)
}

#[test]
fn a_long_line_is_one_line_its_skeleton_the_text() {
    let dir = TempDir::new().unwrap();

    let (survey, chunks) = long_line(&dir, "\n");

    assert_eq!((survey.len, survey.lines), (21, 2));
    let lines = chunks[1].lines();
    assert_eq!(lines[0].text, "{\"a\":\"0123456789\"}");
    assert_eq!(
        (lines[0].offset, lines[0].end, chunks[1].end()),
        (2, 21, 21)
    );
    assert_eq!(lines[0].long.map(|l| l.text_length()), Some(18));
    assert_eq!(chunks[1].newline_after(20), Some(b"\n".as_slice()));
    assert_eq!(chunks[1].newline_after(21), None);
    assert_eq!(chunks[0].newline_after(1), Some(b"\n".as_slice()));
}

#[test]
fn a_long_line_still_being_written_waits_unless_it_parses() {
    let dir = TempDir::new().unwrap();

    let (survey, chunks) = long_line(&dir, "");
    assert_eq!((survey.lines, chunks[1].lines().len()), (2, 1));
    // Its last byte is no newline to come.
    assert_eq!(chunks[1].newline_after(19), None);

    let (survey, chunks) = long_line(&dir, "[");
    assert_eq!((survey.lines, chunks[1].lines().len()), (1, 0));
}

#[test]
fn a_part_of_a_long_line_hashes_as_its_bytes_do_unless_it_changed() {
    let dir = TempDir::new().unwrap();
    let (survey, chunks) = long_line(&dir, "\n");
    let mut hash = Zeroed::new(&[]);

    for chunk in &chunks {
        chunk.hash(survey.path(), (1, 9), &mut hash).unwrap();
    }

    assert_eq!(hash.digest(), Digest::of(&[b"\n{\"a\":\"0"]));
    std::fs::write(survey.path(), "x\n{\"a\":\"0123456780\"}\n").unwrap();
    let err = chunks[1]
        .hash(survey.path(), (2, 9), &mut hash)
        .unwrap_err();
    assert!(matches!(err, IngestError::Changed { .. }), "{err}");
}

#[test]
fn a_part_of_a_long_line_past_its_first_read_hashes_without_the_bytes_before() {
    let dir = TempDir::new().unwrap();
    let text = format!("{{\"a\":\"{}\"}}\n", "0123456789".repeat(READ / 4));
    let survey = surveyed(&dir, &text, 4);
    let part = (READ + 5, 2 * READ + 5);
    let mut hash = Zeroed::new(&[]);

    let chunk = survey.windows().unwrap().next().unwrap().unwrap();
    let range = (part.0 as u64, part.1 as u64);
    chunk.hash(survey.path(), range, &mut hash).unwrap();

    let bytes = &text.as_bytes()[part.0..part.1];
    assert_eq!(hash.digest(), Digest::of(&[bytes]));
}

#[test]
fn a_long_line_that_is_not_utf8_fails_the_survey() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, b"abcdefg\xff\n").unwrap();

    assert!(matches!(
        Survey::of(&path, 2, u64::MAX, &|| false),
        Err(IngestError::NotUtf8(_))
    ));
}

#[test]
fn a_long_line_that_cannot_be_read_again_is_an_error() {
    let dir = TempDir::new().unwrap();
    let survey = surveyed(&dir, "{\"a\":\"abcdefgh\"}\n", 4);
    let path = dir.path().join("t.jsonl");
    std::fs::remove_file(&path).unwrap();
    let long = Long {
        offset: 0,
        length: 17,
        digest: Digest::of(&[b"other"]),
        terminated: true,
    };

    let chunk = survey.chunk(Piece::Long(long)).err().unwrap();
    let hashed = hash_long(&path, &long, (0, 17), &mut Zeroed::new(&[])).unwrap_err();

    assert!(matches!(chunk, IngestError::Read { .. }), "{chunk}");
    assert!(matches!(hashed, IngestError::Read { .. }), "{hashed}");

    std::fs::write(&path, "{\"a\":\"ABCDEFGH\"}\n").unwrap();
    let changed = survey.chunk(Piece::Long(long)).err().unwrap();
    assert!(matches!(changed, IngestError::Changed { .. }), "{changed}");
}

#[test]
fn a_terminated_long_line_that_is_no_json_is_still_a_line() {
    let dir = TempDir::new().unwrap();

    let survey = surveyed(&dir, "not json, and past the window\n", 4);

    assert_eq!(survey.lines, 1);
    assert_eq!(read_again(&survey).unwrap(), [(0, String::new())]);
}

#[test]
fn a_survey_whose_deadline_passes_between_two_windows_fails() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "a\nb\nc\n").unwrap();
    let asked = std::cell::Cell::new(0);
    let passed = || asked.replace(asked.get() + 1) == 2;

    let cut = Survey::of(&path, 2, u64::MAX, &passed);

    assert!(matches!(cut, Err(IngestError::DeadlinePassed)));
    assert_eq!(asked.get(), 3, "one look before each window");
}
