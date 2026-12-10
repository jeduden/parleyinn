use std::fs;

use testkit::TempDir;

use super::*;
use crate::usage_report::{FileUse, Handed};

fn put(dir: &Path, name: &str, text: &str) {
    let path = dir.join(CONTEXT).join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn a_requirement_id_is_capitals_a_hyphen_and_digits() {
    for id in ["PIN-02", "ENG-28", "INJ-10", "AB-1234", "ABCDEF-99"] {
        assert!(is_id(id), "{id}");
    }
    for no in [
        "pin-02",
        "P-02",
        "ABCDEFG-02",
        "PIN-2",
        "PIN-12345",
        "PIN-0a",
        "PIN02",
        "PIN-",
        "-02",
        "I2",
    ] {
        assert!(!is_id(no), "{no}");
    }
}

#[test]
fn ids_quoted_in_more_than_one_context_file_count_their_repeats_and_bytes() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "a.md",
        "PIN-02 text\nsee ENG-28, `PIN-02`.\nnone\n",
    );
    put(
        dir.path(),
        "b.md",
        "PIN-02 text\nENG-28 more words\nONLY-11\n",
    );
    put(dir.path(), "c.md", "PIN-02 again\n");
    put(dir.path(), "notes.txt", "PIN-02 not a context file\n");
    let mut notes = Vec::new();

    let d = measure(dir.path(), &[], &mut notes);

    assert!(notes.is_empty());
    assert_eq!(d.context_files, 3);
    assert_eq!(d.context_bytes, 90);
    assert_eq!((d.ids_quoted, d.ids_repeated, d.repeats), (3, 2, 3));
    // PIN-02: b's 12 bytes and c's 13; ENG-28: b's 18.
    assert_eq!(d.repeat_bytes, 12 + 13 + 18);
    assert_eq!(
        d.top,
        vec![
            Repeated {
                id: "PIN-02".to_owned(),
                files: 3,
                bytes: 25
            },
            Repeated {
                id: "ENG-28".to_owned(),
                files: 2,
                bytes: 18
            },
        ]
    );
}

#[test]
fn a_context_file_that_does_not_read_is_a_note_and_a_missing_directory_is_none() {
    let dir = TempDir::new().unwrap();
    let mut notes = Vec::new();
    assert_eq!(measure(dir.path(), &[], &mut notes), Duplication::default());
    assert!(notes.is_empty());

    fs::create_dir_all(dir.path().join(CONTEXT).join("dir.md")).unwrap();
    let d = measure(dir.path(), &[], &mut notes);
    assert_eq!(d.context_files, 0);
    assert!(notes[0].starts_with("read review/context/dir.md"));
}

fn generalist(agent: &str, attempt: &str, bundle: u64, read: bool) -> RunUse {
    RunUse {
        agent: agent.to_owned(),
        tier: "generalist".to_owned(),
        attempt: attempt.to_owned(),
        handed: Handed {
            bundle_bytes: bundle,
            ..Handed::default()
        },
        files: if read {
            vec![FileUse {
                path: "review/bundle.md".to_owned(),
                tool: "read".to_owned(),
                ..FileUse::default()
            }]
        } else {
            Vec::new()
        },
        ..RunUse::default()
    }
}

#[test]
fn the_bundle_is_counted_once_for_each_generalist_s_last_run() {
    let dir = TempDir::new().unwrap();
    let runs = vec![
        generalist("review-spec", "final", 900, false),
        generalist("review-code", "first", 900, true),
        generalist("review-code", "final", 900, true),
        RunUse {
            agent: "lang-rust".to_owned(),
            tier: "specialist".to_owned(),
            ..RunUse::default()
        },
    ];

    let d = measure(dir.path(), &runs, &mut Vec::new());

    assert_eq!(d.bundle_bytes, 900);
    assert_eq!(
        d.bundle_to,
        vec![
            BundleUse {
                agent: "review-code".to_owned(),
                bytes: 900,
                read: true
            },
            BundleUse {
                agent: "review-spec".to_owned(),
                bytes: 900,
                read: false
            },
        ]
    );
}

#[test]
fn a_context_directory_that_cannot_be_listed_is_a_note() {
    let dir = TempDir::new().unwrap();
    // `review/context` is a file, so it lists as nothing but an error.
    fs::create_dir_all(dir.path().join("review")).unwrap();
    fs::write(dir.path().join(CONTEXT), "x").unwrap();
    let mut notes = Vec::new();

    let d = measure(dir.path(), &[], &mut notes);

    assert_eq!(d.context_files, 0);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("read review/context:"));
}

#[test]
fn a_final_run_is_the_last_whichever_order_the_runs_come_in() {
    for runs in [
        vec![
            generalist("review-code", "second", 100, false),
            generalist("review-code", "final", 900, true),
        ],
        vec![
            generalist("review-code", "final", 900, true),
            generalist("review-code", "second", 100, false),
        ],
    ] {
        let got = bundles(&runs);

        assert_eq!(
            got,
            vec![BundleUse {
                agent: "review-code".to_owned(),
                bytes: 900,
                read: true
            }]
        );
    }
}
