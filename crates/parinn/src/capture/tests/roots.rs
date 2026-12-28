//! SEC-18 on live ingest: each transcript path is resolved within the
//! allowed roots before each read.

use super::*;

#[cfg(unix)]
#[test]
fn a_transcript_outside_the_roots_or_a_link_swapped_in_is_refused_once() {
    let f = Fixture::new();
    let outside = f.dir.path().join("elsewhere.jsonl");
    std::fs::write(&outside, line(1, None)).unwrap();
    f.bind(SESSION, &outside, HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    assert_eq!(f.counted(), ["path_outside_allowed_roots"]);

    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    let subagent = f.subagent("a2");
    std::fs::write(&subagent, line(1, None)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    let read = running.transcripts.get(&subagent).copied();
    let secret = f.dir.path().join("id_ed25519");
    std::fs::write(&secret, "key\n").unwrap();
    std::fs::remove_file(&subagent).unwrap();
    std::os::unix::fs::symlink(&secret, &subagent).unwrap();
    running.poll();
    running.poll();

    assert_eq!(f.counted(), ["path_outside_allowed_roots"]);
    let after = running.transcripts.get(&subagent).copied();
    assert_eq!(after, read, "the link is never read");
}

/// A transcript bound before its project directory exists is resolved
/// again before each read: that directory made later as a link out of
/// the roots is refused, audited once, and never read (SEC-18).
#[cfg(unix)]
#[test]
fn a_transcript_bound_before_its_directory_exists_is_resolved_again_before_each_read() {
    let f = Fixture::new();
    let fresh = f.dir.path().join("projects").join("new");
    let main = fresh.join(format!("{SESSION}.jsonl"));
    f.bind(SESSION, &main, HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    assert_eq!(
        running.sessions.len(),
        1,
        "bound while its directory is missing"
    );
    let outside = f.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join(format!("{SESSION}.jsonl")), line(1, None)).unwrap();
    std::os::unix::fs::symlink(&outside, &fresh).unwrap();

    running.poll();
    running.poll();

    assert_eq!(f.counted(), ["path_outside_allowed_roots"]);
    assert!(running.transcripts.is_empty(), "{:?}", running.transcripts);
}

/// A known subagent's transcript is resolved again before each read:
/// its directory swapped for a link out of the roots after its first
/// read is refused, audited once, and not read again (SEC-18).
#[cfg(unix)]
#[test]
fn a_known_subagent_s_directory_swapped_for_a_link_is_refused_before_its_next_read() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    let subagent = f.subagent("a3");
    std::fs::write(&subagent, line(1, None)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    let read = running.transcripts.get(&subagent).copied();
    assert!(read.is_some_and(|r| r > 0), "read once: {read:?}");
    let outside = f.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let grown = line(1, None) + &line(2, None);
    std::fs::write(outside.join("agent-a3.jsonl"), grown).unwrap();
    let directory = subagent.parent().unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    std::os::unix::fs::symlink(&outside, directory).unwrap();

    running.poll();
    running.poll();

    assert_eq!(f.counted(), ["path_outside_allowed_roots"]);
    assert_eq!(
        running.transcripts.get(&subagent).copied(),
        read,
        "not read again"
    );
}

/// A link swapped in for a transcript between its check and its open is
/// refused by the open: that transcript is dropped, its binding with it
/// when it is a main run's, and the refusal is audited once (SEC-18).
#[test]
fn a_transcript_the_open_refuses_as_a_link_is_dropped_and_refused_once() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    let refused = || IngestError::Read {
        path: f.main(),
        source: io::Error::from(io::ErrorKind::InvalidInput),
    };

    running.failed(&f.main(), &refused());
    running.failed(&f.main(), &refused());

    assert_eq!(f.counted(), ["path_outside_allowed_roots"]);
    assert!(!running.transcripts.contains_key(&f.main()));
    assert!(running.sessions.is_empty(), "its binding is dropped");
}

/// The line fields of a transcript no longer held are not read.
#[test]
fn line_fields_of_a_transcript_no_longer_held_are_not_read() {
    let f = Fixture::new();
    let mut running = f.running(Some(HARNESS), None);

    running.read_line_fields(&f.main(), &|| false);

    assert!(running.transcripts.is_empty());
    assert!(f.counted().is_empty());
}

/// A transcript not written yet is no failure; one that disappeared
/// while it was read is, and is audited and counted (REC-08, I6).
#[test]
fn a_transcript_that_disappeared_while_it_was_read_is_audited() {
    let f = Fixture::new();
    let mut running = f.running(Some(HARNESS), None);
    let not_found = || io::Error::from(io::ErrorKind::NotFound);

    running.failed(
        &f.main(),
        &IngestError::Read {
            path: f.main(),
            source: not_found(),
        },
    );
    assert!(f.counted().is_empty(), "not written yet");
    running.failed(
        &f.main(),
        &IngestError::Gone {
            path: f.main(),
            source: not_found(),
        },
    );

    assert_eq!(f.counted(), ["live_ingest_failed"]);
}
