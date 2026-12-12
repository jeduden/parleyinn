use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use testkit::TempDir;

use super::*;

const PREV: &str = "1111111111111111111111111111111111111111";
const HEAD: &str = "2222222222222222222222222222222222222222";

fn sessions(dir: &TempDir, interdiff: bool, now: u64) -> Sessions {
    Sessions {
        dir: dir.path().join("kept"),
        workdir: "/w/x".into(),
        config: dir.path().join("config"),
        head: Some(HEAD.to_owned()),
        previous_head: Some(PREV.to_owned()),
        interdiff,
        now: Box::new(move || now),
    }
}

fn kept(s: &Sessions, head: &str, ended_at: u64) {
    fs::create_dir_all(&s.dir).unwrap();
    fs::write(s.transcript("review-code"), "{}\n").unwrap();
    let record = Record {
        session_id: "abc-1".to_owned(),
        head_sha: head.to_owned(),
        workdir: "/w/x".to_owned(),
        ended_at,
    };
    fs::write(
        s.record_file("review-code"),
        serde_json::to_string(&record).unwrap(),
    )
    .unwrap();
}

fn why(s: &Sessions) -> String {
    let choice = s.choose("review-code");
    assert!(choice.resume.is_none());
    assert!(!choice.note.resumed);
    choice.note.why
}

#[test]
fn a_whole_current_session_at_the_previous_head_resumes() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, true, 1_000 + MAX_AGE_SECONDS);
    kept(&s, PREV, 1_000);

    let choice = s.choose("review-code");

    assert_eq!(choice.resume.as_deref(), Some("abc-1"));
    assert!(choice.note.resumed);
}

#[test]
fn a_full_round_is_fresh() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, false, 1_000);
    kept(&s, PREV, 1_000);

    assert_eq!(why(&s), FULL);
}

#[test]
fn an_agent_with_no_kept_session_is_fresh() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, true, 1_000);
    assert_eq!(why(&s), NONE);

    // One of the two files is no session.
    kept(&s, PREV, 1_000);
    fs::remove_file(s.record_file("review-code")).unwrap();
    assert_eq!(why(&s), NONE);

    // A name that is no file name keeps none.
    assert_eq!(s.choose("../x").note.why, NONE);
}

#[test]
fn a_record_that_does_not_read_is_fresh_and_says_so() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, true, 1_000);
    kept(&s, PREV, 1_000);
    fs::write(s.record_file("review-code"), "not json").unwrap();
    assert_eq!(why(&s), UNREADABLE);

    fs::write(
        s.record_file("review-code"),
        r#"{"session_id":"../up","head_sha":"x","workdir":"/w/x","ended_at":1}"#,
    )
    .unwrap();
    assert_eq!(why(&s), UNREADABLE);
}

#[test]
fn a_session_at_another_head_is_fresh() {
    let dir = TempDir::new().unwrap();
    let mut s = sessions(&dir, true, 1_000);
    kept(&s, HEAD, 1_000);
    assert_eq!(why(&s), MISMATCH);

    kept(&s, PREV, 1_000);
    s.previous_head = None;
    assert_eq!(why(&s), MISMATCH);
}

#[test]
fn a_session_that_ran_in_another_work_directory_is_fresh() {
    let dir = TempDir::new().unwrap();
    let mut s = sessions(&dir, true, 1_000);
    kept(&s, PREV, 1_000);
    s.workdir = "/w/y".into();

    assert_eq!(why(&s), ELSEWHERE);
}

#[test]
fn a_session_older_than_fifty_minutes_is_fresh() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, true, 1_000 + MAX_AGE_SECONDS + 1);
    kept(&s, PREV, 1_000);

    assert_eq!(why(&s), OLD);
}

#[test]
fn a_clock_behind_the_record_counts_as_no_age() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, true, 10);
    kept(&s, PREV, 1_000);

    assert!(s.choose("review-code").note.resumed);
}

#[test]
fn a_work_directory_is_named_with_hyphens_for_every_other_character() {
    assert_eq!(munged(Path::new("/tmp/a.b_c/x y")), "-tmp-a-b-c-x-y");
}

#[test]
fn names_are_safe_only_as_file_names() {
    assert!(safe("review-code_2"));
    assert!(!safe(""));
    assert!(!safe("a/b"));
    assert!(!safe(".."));
}

fn transcript_of(s: &Sessions, cwd: &str, id: &str) -> PathBuf {
    let place = s.place(Path::new(cwd));
    fs::create_dir_all(&place).unwrap();
    let file = place.join(format!("{id}.jsonl"));
    fs::write(&file, "line\n").unwrap();
    file
}

fn log(id: &str, cwd: &str) -> RunLog {
    RunLog {
        session_id: id.to_owned(),
        cwd: cwd.to_owned(),
        ..RunLog::default()
    }
}

#[test]
fn a_run_s_session_is_kept_with_its_head_and_end() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, false, 4_242);
    transcript_of(&s, "/w/x", "sid-9");

    s.keep("review-code", &log("sid-9", "/w/x")).unwrap();

    assert_eq!(
        fs::read_to_string(s.transcript("review-code")).unwrap(),
        "line\n"
    );
    let record: Record =
        serde_json::from_str(&fs::read_to_string(s.record_file("review-code")).unwrap()).unwrap();
    assert_eq!(
        record,
        Record {
            session_id: "sid-9".to_owned(),
            head_sha: HEAD.to_owned(),
            workdir: "/w/x".to_owned(),
            ended_at: 4_242
        }
    );
}

#[test]
fn a_transcript_is_found_under_any_place_when_the_name_rule_misses() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, false, 1);
    transcript_of(&s, "/elsewhere", "sid-9");

    s.keep("review-code", &log("sid-9", "/w/x")).unwrap();
    s.keep("review-code", &log("sid-9", "")).unwrap();
}

#[test]
fn a_session_that_cannot_be_kept_says_why() {
    let dir = TempDir::new().unwrap();
    let mut s = sessions(&dir, false, 1);
    assert!(
        s.keep("review-code", &log("", "/w"))
            .unwrap_err()
            .contains("names no session")
    );
    assert!(
        s.keep("..", &log("sid", "/w"))
            .unwrap_err()
            .contains("no name")
    );
    assert!(
        s.keep("review-code", &log("sid", "/w"))
            .unwrap_err()
            .contains("no transcript")
    );
    transcript_of(&s, "/w", "sid");
    s.head = None;
    assert!(
        s.keep("review-code", &log("sid", "/w"))
            .unwrap_err()
            .contains("head is unknown")
    );
    s.head = Some(HEAD.to_owned());
    fs::write(&s.dir, "a file where the directory goes").unwrap();
    assert!(
        s.keep("review-code", &log("sid", "/w"))
            .unwrap_err()
            .contains("keep session")
    );
}

#[test]
fn a_kept_transcript_is_put_back_where_the_harness_reads_it() {
    let dir = TempDir::new().unwrap();
    let mut s = sessions(&dir, true, 1);
    kept(&s, PREV, 1);
    s.workdir = "/w/x.y".into();

    s.restore("review-code", "abc-1").unwrap();

    let to = s.config.join("projects/-w-x-y/abc-1.jsonl");
    assert_eq!(fs::read_to_string(to).unwrap(), "{}\n");
}

#[test]
fn a_transcript_that_cannot_be_put_back_says_so() {
    let dir = TempDir::new().unwrap();
    let s = sessions(&dir, true, 1);

    let e = s.restore("review-code", "abc-1").unwrap_err();

    assert!(e.starts_with("restore "), "{e}");
}

#[test]
fn the_resumed_prompt_names_the_pack_and_asks_for_the_whole_report() {
    let prompt = resumed_prompt("review/packs/review-code.md");

    assert!(prompt.contains("`review/packs/review-code.md`"));
    assert!(prompt.contains("new push follows your last report"));
    assert!(prompt.contains("keep each earlier finding that still holds"));
}

#[test]
fn the_clock_is_read_each_time() {
    static NOW: AtomicU64 = AtomicU64::new(5);
    let dir = TempDir::new().unwrap();
    let mut s = sessions(&dir, true, 0);
    s.now = Box::new(|| NOW.load(Ordering::SeqCst));
    kept(&s, PREV, 5);
    assert!(s.choose("review-code").note.resumed);

    NOW.store(5 + MAX_AGE_SECONDS + 1, Ordering::SeqCst);
    assert_eq!(why(&s), OLD);
}

#[test]
fn the_config_directory_is_the_credential_s_then_the_variable_s_then_home_s() {
    let c = Some(Path::new("/cred"));
    assert_eq!(config_of(c, Some("/v"), Some("/h")), Path::new("/cred"));
    assert_eq!(config_of(None, Some("/v"), Some("/h")), Path::new("/v"));
    assert_eq!(
        config_of(None, Some(""), Some("/h")),
        Path::new("/h/.claude")
    );
    assert_eq!(config_of(None, None, Some("/h")), Path::new("/h/.claude"));
}

#[test]
fn the_machine_clock_is_past_2024() {
    assert!(unix_now() > 1_700_000_000);
}
