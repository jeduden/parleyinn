use super::*;
use crate::capture::MARKERS;
use crate::capture::tests::Fixture;

/// What the start marker names of a server that ingests `transcripts` and
/// holds no run seat's key.
pub(in crate::capture) fn naming(transcripts: &[PathBuf]) -> Named {
    Named {
        transcripts: transcripts.to_vec(),
        ..Named::default()
    }
}

fn named(transcripts: &[&str], run_seats: &[u8]) -> Named {
    let transcripts: Vec<PathBuf> = transcripts.iter().map(PathBuf::from).collect();
    let writers = run_seats.iter().map(|n| WriterId::derive(&[*n; 32]));

    Named {
        run_seats: writers.collect(),
        ..naming(&transcripts)
    }
}

#[test]
fn a_start_marker_names_each_transcript_and_run_seat_on_a_line_of_its_own() {
    let both = named(&["/t/a.jsonl", "/t/b.jsonl"], &[1, 2]);

    let text = both.text();

    let writers = [WriterId::derive(&[1; 32]), WriterId::derive(&[2; 32])];
    assert_eq!(
        text,
        format!(
            "/t/a.jsonl\n/t/b.jsonl\nrun-seat writer {}\nrun-seat writer {}\n",
            writers[0], writers[1]
        )
    );
    assert_eq!(Named::read(&text), both);
    assert_eq!(Named::read(""), Named::default());
    assert_eq!(Named::default().text(), "");
}

/// I6: a run seat's line that names no writer is told, never taken for a
/// transcript's.
#[test]
fn a_run_seat_s_line_that_names_no_writer_is_counted_and_a_path_is_a_transcript() {
    let path = "/t/run-seat writer a.jsonl";

    let read = Named::read(&["run-seat writer 12", path, "run-seat writer "].join("\n"));

    let transcript = named(&[path], &[]);
    assert_eq!(
        read,
        Named {
            unread: 2,
            ..transcript.clone()
        }
    );
    assert_eq!(read.text(), transcript.text());
}

#[test]
fn a_transcript_whose_path_holds_a_line_break_or_a_percent_sign_is_on_one_line() {
    let writer = WriterId::derive(&[1; 32]);
    let two = format!("/t/a\nrun-seat writer {writer}\n.jsonl");
    let both = named(&[&two, "/t/50%0A \r.jsonl"], &[]);

    let text = both.text();

    assert_eq!(
        text,
        format!("/t/a%0Arun-seat writer {writer}%0A.jsonl\n/t/50%250A \r.jsonl\n")
    );
    assert_eq!(Named::read(&text), both, "it names no more, and all of it");
}

#[test]
fn a_start_marker_names_all_of_another_when_it_misses_nothing_of_it() {
    let marker = named(&["/t/a.jsonl", "/t/b.jsonl"], &[1, 2]);

    for (other, all) in [
        (named(&[], &[]), true),
        (named(&["/t/b.jsonl"], &[2]), true),
        (marker.clone(), true),
        (named(&["/t/c.jsonl"], &[]), false),
        (named(&["/t/a.jsonl"], &[3]), false),
    ] {
        assert_eq!(marker.names_all_of(&other), all, "{other:?}");
    }
}

#[test]
fn a_start_marker_rewritten_keeps_its_path_and_one_it_cannot_write_keeps_the_old() {
    let f = Fixture::new();
    let first = StartMarker::leave(&f.home, naming(&[f.main()]), None).unwrap();
    let (path, both) = (first.path.clone(), naming(&[f.main(), f.subagent("a")]));
    let second = StartMarker::leave(&f.home, both, Some(first)).unwrap();
    assert_eq!(second.path, path);
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 2);

    std::fs::remove_dir_all(f.home.root().join(MARKERS)).unwrap();
    let unwritten = StartMarker::leave(&f.home, naming(&[f.main()]), Some(second)).unwrap_err();
    assert_eq!(unwritten.old.unwrap().path, path);
    assert!(StartMarker::leave(&f.home, naming(&[]), None).is_ok());
}
