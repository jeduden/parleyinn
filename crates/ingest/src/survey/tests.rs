use super::*;
use testkit::TempDir;

fn read_again(survey: &Survey) -> Result<Vec<(u64, String)>, IngestError> {
    survey.windows()?.collect()
}

fn surveyed(dir: &TempDir, text: &str, limit: usize) -> Survey {
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, text).unwrap();
    Survey::of(&path, limit, u64::MAX).unwrap()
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
        [(0, "a\n".to_owned()), (2, "b\n".to_owned())]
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
fn a_window_that_is_not_utf8_fails_the_survey() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, [b'a', b'\n', 0xff, b'\n']).unwrap();

    assert!(matches!(
        Survey::of(&path, 2, u64::MAX),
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
        .unwrap_err();

    assert!(matches!(err, IngestError::Read { .. }), "{err}");
}
