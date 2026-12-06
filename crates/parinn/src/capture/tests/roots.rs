//! SEC-18 on live ingest: each transcript path is resolved within the
//! allowed roots before each read.

use super::*;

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
    #[cfg(unix)]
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
