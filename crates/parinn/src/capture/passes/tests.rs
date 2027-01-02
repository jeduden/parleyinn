use testkit::TempDir;

use super::*;

fn transcripts() -> (TempDir, PathBuf, PathBuf) {
    let dir = TempDir::new().unwrap();
    let main = dir.path().join("s.jsonl");
    let subagents = ingest::run::subagents(&main);
    fs::create_dir_all(&subagents).unwrap();
    fs::write(&main, "12").unwrap();

    (dir, main, subagents)
}

#[test]
fn a_directory_lists_its_transcripts_none_where_missing_and_fails_where_it_is_none() {
    let (_dir, main, subagents) = transcripts();
    let agent = subagents.join("a.jsonl");
    fs::write(&agent, "").unwrap();
    fs::write(subagents.join("a.meta.json"), "").unwrap();

    assert_eq!(subagent_transcripts(&subagents).unwrap(), [agent]);
    assert!(
        subagent_transcripts(&subagents.join("none"))
            .unwrap()
            .is_empty()
    );
    assert!(subagent_transcripts(&main).is_err());
}

#[test]
fn a_stamp_is_kept_of_each_main_transcript_and_its_subagents_links_unfollowed() {
    let (dir, main, subagents) = transcripts();
    let (agent, link) = (subagents.join("a.jsonl"), subagents.join("l.jsonl"));
    fs::write(&agent, "123").unwrap();
    fs::write(subagents.join("a.meta.json"), "1").unwrap();
    std::os::unix::fs::symlink("x", &link).unwrap();
    let missing = dir.path().join("t.jsonl");
    // A file where the directory of subagents' transcripts would be.
    let other = dir.path().join("u.jsonl");
    let unlisted = ingest::run::subagents(&other);
    fs::create_dir_all(unlisted.parent().unwrap()).unwrap();
    fs::write(&unlisted, "").unwrap();

    let found = stamps(&[main.clone(), missing.clone(), other.clone()]);

    let lengths: BTreeMap<_, _> = found
        .into_iter()
        .map(|(path, stamp)| (path, stamp.map(|(length, _)| length)))
        .collect();
    let wanted = [
        (main, Some(2)),
        (missing, None),
        (agent, Some(3)),
        (link, Some(1)),
        (other, None),
        (unlisted, None),
    ];
    assert_eq!(lengths, BTreeMap::from(wanted));
}

#[test]
fn what_is_written_after_a_complete_pass_began_is_unread() {
    let (_dir, main, subagents) = transcripts();
    let passes = Passes::default();
    assert!(!passes.unread(), "no transcript is served yet");

    passes.serve(vec![main]);
    assert!(passes.unread(), "served, and no pass read it yet");
    passes.complete(passes.begin());
    assert!(!passes.unread());

    let pass = passes.begin();
    fs::write(subagents.join("new.jsonl"), "1").unwrap();
    passes.complete(pass);
    assert!(passes.unread(), "a subagent appeared during the pass");
}

#[test]
fn a_transcript_rewritten_to_the_same_length_is_unread() {
    let (_dir, main, _) = transcripts();
    let passes = Passes::default();
    passes.serve(vec![main.clone()]);
    passes.complete(passes.begin());

    fs::write(&main, "21").unwrap();
    let later = SystemTime::UNIX_EPOCH + Duration::from_secs(4_000_000_000);
    let file = fs::File::options().write(true).open(&main).unwrap();
    file.set_modified(later).unwrap();

    assert!(passes.unread());
}

#[test]
fn an_ask_names_the_last_pass_begun_and_a_pass_counts_once_complete() {
    let passes = Passes::default();
    let before = passes.begin();

    assert_eq!((passes.ask(), passes.complete_to()), (1, 0));
    passes.complete(before);
    assert_eq!((passes.ask(), passes.complete_to()), (1, 1));
}

#[test]
fn a_rest_ends_at_an_ask_and_the_next_one_runs_its_time() {
    let passes = Passes::default();
    passes.ask();
    let started = crate::capture::now_instant();

    passes.rest(Duration::from_secs(20));

    assert!(started.elapsed() < Duration::from_secs(10));

    assert!(!passes.state().asked);
    let (resting, time) = (crate::capture::now_instant(), Duration::from_millis(20));
    passes.rest(time);
    assert!(resting.elapsed() >= time, "{:?}", resting.elapsed());
}
