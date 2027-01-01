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
fn the_lengths_are_those_of_each_main_transcript_and_its_subagents_links_unfollowed() {
    let (dir, main, subagents) = transcripts();
    let (agent, link) = (subagents.join("a.jsonl"), subagents.join("l.jsonl"));
    fs::write(&agent, "123").unwrap();
    fs::write(subagents.join("a.meta.json"), "1").unwrap();
    std::os::unix::fs::symlink("x", &link).unwrap();
    let missing = dir.path().join("t.jsonl");

    let found = lengths(&[main.clone(), missing.clone()]);

    let wanted = [
        (main, Some(2)),
        (missing, None),
        (agent, Some(3)),
        (link, Some(1)),
    ];
    assert_eq!(found, BTreeMap::from(wanted));
}

#[test]
fn what_is_written_after_a_complete_pass_began_is_unread() {
    let (_dir, main, subagents) = transcripts();
    let passes = Passes::default();
    assert!(!passes.unread(), "no transcript is served yet");

    let pass = passes.begin(vec![main.clone()]);
    assert!(passes.unread(), "no pass read it yet");
    passes.complete(pass);
    assert!(!passes.unread());

    let pass = passes.begin(vec![main]);
    fs::write(subagents.join("new.jsonl"), "1").unwrap();
    passes.complete(pass);
    assert!(passes.unread(), "a subagent appeared during the pass");
}

#[test]
fn only_a_pass_begun_after_the_ask_and_complete_answers_it() {
    let passes = Passes::default();
    let before = passes.begin(Vec::new());
    let asked = passes.ask();

    passes.complete(before);
    assert!(!passes.read_since(asked));
    let after = passes.begin(Vec::new());
    assert!(!passes.read_since(asked));
    passes.complete(after);

    assert!(passes.read_since(asked));
}

#[test]
fn a_rest_ends_at_an_ask_and_the_next_one_runs_its_time() {
    let passes = Passes::default();
    passes.ask();

    // An ask that did not end it would hold the test for the hour.
    passes.rest(Duration::from_secs(3600));

    assert!(!passes.state().asked);
    passes.rest(Duration::from_millis(1));
}
