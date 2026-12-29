use super::*;
use testkit::TempDir;

fn read_text(text: &str) -> io::Result<ReportedFiles> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("report.json");
    fs::write(&path, text).unwrap();
    read(&path)
}

#[test]
fn a_complete_report_names_its_files_and_programs() {
    let files = read_text(
        r#"{"complete":true,"opened":{"/a":"00","/proc/a":null},
            "programs":{"/p":{"sha256":"01","interpreter":"/i","loader":null},
                        "/made":{"sha256":null,"interpreter":null,"loader":"/l"}}}"#,
    )
    .unwrap();

    assert_eq!(files.opened["/a"].as_deref(), Some("00"));
    assert_eq!(files.opened["/proc/a"], None);
    assert_eq!(files.programs["/p"].sha256.as_deref(), Some("01"));
    assert_eq!(files.programs["/p"].interpreter.as_deref(), Some("/i"));
    assert_eq!(files.programs["/p"].loader, None);
    assert_eq!(files.programs["/made"].sha256, None);
    assert_eq!(files.programs["/made"].loader.as_deref(), Some("/l"));
}

#[test]
fn an_incomplete_partial_or_unreadable_report_is_refused() {
    let incomplete = r#"{"complete":false,"opened":{},"programs":{}}"#;
    let message = read_text(incomplete).unwrap_err().to_string();

    assert!(message.contains("not complete"), "{message}");
    // A restricted check's own report names no files.
    assert!(read_text(r#"{"complete":true}"#).is_err());
    assert!(read_text("not json").is_err());
    assert!(read(Path::new("/nonexistent")).is_err());
}
