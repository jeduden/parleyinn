//! A directory of subagents' transcripts that live ingest cannot list
//! (I6, PRV-14).

use std::time::Duration;

use mcp::tool_call::Runs;

use super::*;

const CALL: &str = "toolu_1";

/// A served harness session with a file where the directory of its
/// subagents' transcripts would be, so that each listing of it fails.
fn unlisted() -> (Fixture, Running, PathBuf) {
    let f = Fixture::new();
    let directory = ingest::run::subagents(&f.main());
    std::fs::create_dir_all(directory.parent().unwrap()).unwrap();
    std::fs::write(&directory, "").unwrap();
    std::fs::write(f.main(), line(1, Some(CALL))).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let running = f.running(Some(HARNESS), None);

    (f, running, directory)
}

#[test]
fn a_subagents_directory_that_cannot_be_listed_is_audited_once_until_it_can() {
    let (f, mut running, directory) = unlisted();

    for failures in 1..=2 {
        running.look();
        running.look();
        assert_eq!(f.details("live_ingest_failed").len(), failures);

        std::fs::remove_file(&directory).unwrap();
        running.look();
        std::fs::write(&directory, "").unwrap();
    }

    let details = f.details("live_ingest_failed");
    assert!(
        details.iter().all(|d| d.contains("could not be listed")),
        "{details:?}"
    );
}

#[test]
fn a_call_s_run_is_untold_while_a_subagents_directory_cannot_be_listed() {
    let (f, mut running, directory) = unlisted();
    for _ in 0..3 {
        running.look();
    }
    let finder = Finder(f.shared.clone());

    let looked = finder.find(CALL, Duration::from_millis(30));
    assert_eq!(looked.runs, [SESSION]);
    assert!(looked.unread, "{looked:?}");

    std::fs::remove_file(&directory).unwrap();
    running.look();
    assert!(!finder.find(CALL, Duration::from_secs(60)).unread);
}

#[test]
fn only_the_first_listing_to_fail_holds_the_run_ends_back() {
    let (_f, mut running, _) = unlisted();
    running.bind();

    assert!(!running.read_transcripts(&|| false));
    assert!(running.read_transcripts(&|| false));
}

#[test]
fn only_a_path_that_is_not_there_is_gone() {
    let f = Fixture::new();
    let file = f.projects().join("file");
    std::fs::write(&file, "").unwrap();
    let left = |path: &Path| any_left(&BTreeSet::from([path.to_path_buf()]));

    assert!(left(&file));
    assert!(!left(&f.projects().join("gone")));
    assert!(left(&file.join("below")), "no lookup tells");
}
