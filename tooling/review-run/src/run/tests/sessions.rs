//! What a generalist's run does with the harness sessions a review
//! keeps: a fresh run keeps its session, a later interdiff round at the
//! previous head resumes it, and every other run is fresh and says why.

use super::*;
use crate::controls::SystemClock;
use crate::sessions::{MAX_AGE_SECONDS, Record, Sessions, munged};

const PREV: &str = "1111111111111111111111111111111111111111";
const HEAD: &str = "2222222222222222222222222222222222222222";
const ID: &str = "sid-1";

struct World {
    dir: TempDir,
    kept: std::path::PathBuf,
    config: std::path::PathBuf,
}

fn world() -> World {
    let dir = workdir();
    let kept = dir.path().join("kept-sessions");
    let config = dir.path().join("config");
    World { dir, kept, config }
}

fn sessions(w: &World, interdiff: bool, now: u64) -> Sessions {
    Sessions {
        dir: w.kept.clone(),
        workdir: w.dir.path().to_path_buf(),
        config: w.config.clone(),
        head: Some(HEAD.to_owned()),
        previous_head: Some(PREV.to_owned()),
        interdiff,
        now: Box::new(move || now),
    }
}

/// A host whose generalists log a first system line naming the session
/// and write the transcript the harness would.
fn host(w: &World, transcript: bool) -> FakeHost {
    let (workdir, config) = (w.dir.path().to_path_buf(), w.config.clone());
    FakeHost::new(move |c| {
        let out = fake::either(c);
        if agent_of(c).starts_with("review-") {
            let path = c.stdout_to.as_ref().unwrap();
            let init = format!(
                "{{\"type\":\"system\",\"subtype\":\"init\",\"cwd\":{:?},\"session_id\":\"{ID}\"}}\n",
                workdir.display().to_string()
            );
            let log = fs::read_to_string(path).unwrap();
            fs::write(path, init + &log).unwrap();
            if transcript {
                let place = config.join("projects").join(munged(&workdir));
                fs::create_dir_all(&place).unwrap();
                fs::write(place.join(format!("{ID}.jsonl")), "turns\n").unwrap();
            }
        }
        out
    })
}

fn run_on(w: &World, host: &FakeHost, s: Option<&Sessions>) -> (Vec<AgentRun>, Vec<String>) {
    let lines = Mutex::new(Vec::new());
    let runs = review_on(&Review {
        host,
        clock: &SystemClock::default(),
        workdir: w.dir.path(),
        plan: &plan(DISPATCH),
        known: &known(),
        options: options(),
        resume: None,
        keys: None,
        store: None,
        scrubber: None,
        sessions: s,
        progress: &|l| lines.lock().unwrap().push(l.to_owned()),
    })
    .unwrap();
    let lines = lines.lock().unwrap().clone();

    (runs, lines)
}

fn command_of(host: &FakeHost, agent: &str) -> Command {
    let calls = host.calls.lock().unwrap();
    calls.iter().find(|c| agent_of(c) == agent).unwrap().clone()
}

fn note_of<'a>(runs: &'a [AgentRun], name: &str) -> &'a crate::sessions::Note {
    runs.iter()
        .find(|r| r.name == name)
        .unwrap()
        .session
        .as_ref()
        .unwrap()
}

#[test]
fn a_review_without_sessions_runs_as_before() {
    let w = world();
    let host = host(&w, true);

    let (runs, _) = run_on(&w, &host, None);

    let code = command_of(&host, "review-code");
    assert!(code.args.contains(&"--no-session-persistence".to_owned()));
    assert!(!code.args.contains(&"--resume".to_owned()));
    assert!(runs.iter().all(|r| r.session.is_none()));
    assert!(!w.kept.exists());
}

#[test]
fn a_fresh_generalist_keeps_its_session_and_a_specialist_none() {
    let w = world();
    let host = host(&w, true);
    let s = sessions(&w, false, 777);

    let (runs, lines) = run_on(&w, &host, Some(&s));

    let code = command_of(&host, "review-code");
    assert!(!code.args.contains(&"--no-session-persistence".to_owned()));
    assert!(!code.args.contains(&"--resume".to_owned()));
    let rust = command_of(&host, "lang-rust");
    assert!(rust.args.contains(&"--no-session-persistence".to_owned()));
    let note = note_of(&runs, "review-code");
    assert!(!note.resumed);
    assert_eq!(note.why, "this round is a full round");
    assert!(
        runs.iter()
            .find(|r| r.name == "lang-rust")
            .unwrap()
            .session
            .is_none()
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("starts fresh its harness session"))
    );
    assert_eq!(
        fs::read_to_string(w.kept.join("review-code.jsonl")).unwrap(),
        "turns\n"
    );
    let record: Record =
        serde_json::from_str(&fs::read_to_string(w.kept.join("review-code.json")).unwrap())
            .unwrap();
    assert_eq!(
        record,
        Record {
            session_id: ID.to_owned(),
            head_sha: HEAD.to_owned(),
            workdir: w.dir.path().to_string_lossy().into_owned(),
            ended_at: 777
        }
    );
}

/// Keeps a session of `review-code` as an earlier review left it.
fn earlier(w: &World, head: &str, ended_at: u64) {
    fs::create_dir_all(&w.kept).unwrap();
    fs::write(w.kept.join("review-code.jsonl"), "earlier turns\n").unwrap();
    let record = Record {
        session_id: "old-7".to_owned(),
        head_sha: head.to_owned(),
        workdir: w.dir.path().to_string_lossy().into_owned(),
        ended_at,
    };
    fs::write(
        w.kept.join("review-code.json"),
        serde_json::to_string(&record).unwrap(),
    )
    .unwrap();
}

#[test]
fn an_interdiff_round_resumes_the_session_with_every_other_flag_as_a_fresh_run() {
    let w = world();
    earlier(&w, PREV, 100);
    let host = host(&w, true);
    let s = sessions(&w, true, 100 + MAX_AGE_SECONDS);

    let (runs, lines) = run_on(&w, &host, Some(&s));

    let code = command_of(&host, "review-code");
    assert_eq!(arg_after(&code, "--resume"), "old-7");
    assert!(!code.args.contains(&"--no-session-persistence".to_owned()));
    let prompt = prompt_of(&code);
    assert!(
        prompt.starts_with("A new push follows your last report."),
        "{prompt}"
    );
    assert!(prompt.contains("`review/packs/review-code.md`"));
    // Every flag a fresh run has, but the session's.
    let fresh = command_of(&host, "review-spec");
    let flags = |c: &Command| -> Vec<(String, String)> {
        [
            "--agent",
            "--max-turns",
            "--allowedTools",
            "--disallowedTools",
            "--settings",
            "--max-budget-usd",
            "--add-dir",
        ]
        .iter()
        .map(|f| ((*f).to_owned(), arg_after(c, f).to_owned()))
        .collect()
    };
    let mut expected = flags(&fresh);
    expected[0].1 = "review-code".to_owned();
    expected[1].1 = arg_after(&code, "--max-turns").to_owned();
    assert_eq!(flags(&code), expected);
    assert_eq!(code.env, fresh.env);
    // The transcript was put back where the harness reads it, and the
    // run kept its own afterwards.
    let at = w
        .config
        .join("projects")
        .join(munged(w.dir.path()))
        .join("old-7.jsonl");
    assert_eq!(fs::read_to_string(at).unwrap(), "earlier turns\n");
    let note = note_of(&runs, "review-code");
    assert!(note.resumed, "{note:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("resumes its harness session"))
    );
    // The other generalist had no session: fresh, and says so.
    assert_eq!(
        note_of(&runs, "review-spec").why,
        "no previous session of this agent"
    );
    let record: Record =
        serde_json::from_str(&fs::read_to_string(w.kept.join("review-code.json")).unwrap())
            .unwrap();
    assert_eq!(record.session_id, ID);
}

#[test]
fn a_session_at_another_head_or_too_old_is_not_resumed_and_says_why() {
    for (head, ended, now, why) in [
        (HEAD, 100, 100, "did not end at the previous review's head"),
        (
            PREV,
            100,
            100 + MAX_AGE_SECONDS + 1,
            "more than 50 minutes ago",
        ),
    ] {
        let w = world();
        earlier(&w, head, ended);
        let host = host(&w, true);
        let s = sessions(&w, true, now);

        let (runs, _) = run_on(&w, &host, Some(&s));

        let code = command_of(&host, "review-code");
        assert!(!code.args.contains(&"--resume".to_owned()));
        assert!(!prompt_of(&code).starts_with("A new push"));
        let note = note_of(&runs, "review-code");
        assert!(!note.resumed && note.why.contains(why), "{note:?}");
    }
}

#[test]
fn a_transcript_that_cannot_be_put_back_makes_a_fresh_run_that_says_so() {
    let w = world();
    earlier(&w, PREV, 100);
    // The place the transcript goes is a file.
    fs::create_dir_all(&w.config).unwrap();
    fs::write(w.config.join("projects"), "in the way").unwrap();
    let host = host(&w, false);
    let s = sessions(&w, true, 100);

    let (runs, lines) = run_on(&w, &host, Some(&s));

    let code = command_of(&host, "review-code");
    assert!(!code.args.contains(&"--resume".to_owned()));
    let note = note_of(&runs, "review-code");
    assert!(!note.resumed);
    assert!(
        note.why
            .starts_with("its previous session could not be put back"),
        "{note:?}"
    );
    assert!(lines.iter().any(|l| l.contains("could not be put back")));
}

#[test]
fn a_session_that_cannot_be_kept_is_told_and_noted() {
    let w = world();
    let host = host(&w, false);
    let s = sessions(&w, false, 5);

    let (runs, lines) = run_on(&w, &host, Some(&s));

    let note = note_of(&runs, "review-code");
    assert!(!note.resumed);
    assert!(
        note.why.contains("the session was not kept: no transcript"),
        "{note:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("its harness session was not kept"))
    );
    assert!(runs.iter().all(AgentRun::answered));
}

#[test]
fn a_generalist_that_did_not_run_keeps_no_session() {
    let w = world();
    let host = FakeHost::new(|c| {
        if agent_of(c) == "review-code" {
            fake::write_log(c, "");
            return Ok(Output {
                code: Some(1),
                ..Output::default()
            });
        }
        fake::either(c)
    });
    let s = sessions(&w, false, 5);

    let (runs, _) = run_on(&w, &host, Some(&s));

    let run = runs.iter().find(|r| r.name == "review-code").unwrap();
    assert!(!run.answered());
    assert!(!w.kept.join("review-code.json").exists());
}
