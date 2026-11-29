use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::tests::{DEV, NOW, Process, audited};

/// The path of harness session `session`'s transcript under the default
/// transcript root, its directory made.
fn transcript_path(p: &Process, session: &str) -> PathBuf {
    let dir = p.dir.path().join(".claude").join("projects").join("-w-app");
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{session}.jsonl"))
}

/// A `SessionStart` hook input of harness session `session` in Claude
/// Code 2.1.296's recorded shape.
pub(crate) fn session_start(p: &Process, session: &str, source: &str) -> String {
    json!({
        "session_id": session,
        "transcript_path": transcript_path(p, session),
        "cwd": "/w/app",
        "hook_event_name": "SessionStart",
        "source": source,
    })
    .to_string()
}

/// A `UserPromptSubmit` hook input of `session` for prompt `prompt_id`.
fn user_prompt_submit(p: &Process, session: &str, prompt_id: &str, prompt: &str) -> String {
    json!({
        "session_id": session,
        "transcript_path": transcript_path(p, session),
        "cwd": "/w/app",
        "prompt_id": prompt_id,
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": prompt,
    })
    .to_string()
}

fn store(p: &Process) -> Store {
    Store::open(&p.parinn_home().join("store.db")).unwrap()
}

/// What the store keeps on disk: its file, and the log a hook handler
/// leaves to the next opener.
fn stored(p: &Process) -> String {
    let file = |name: &str| fs::read(p.parinn_home().join(name)).unwrap_or_default();
    let text = [file("store.db"), file("store.db-wal")].concat();
    String::from_utf8_lossy(&text).into_owned()
}

fn held(p: &Process) -> Vec<store::Held> {
    store(p).hook_observations().unwrap()
}

/// Runs the hook `hook` on `input`.
fn hook(
    p: &mut Process,
    hook: &str,
    input: impl FnOnce(&Process) -> String,
) -> (u8, String, String) {
    p.lines = vec![input(p)];
    p.invoke(&["hook", hook], &DEV)
}

/// Each audit entry's counter and detail.
fn entries(p: &Process) -> Vec<(Option<String>, String)> {
    audited(p)
        .into_iter()
        .map(|e| (e.counter, e.detail))
        .collect()
}

fn markers(p: &Process) -> Vec<String> {
    fs::read_dir(p.parinn_home().join(MARKERS))
        .map(|l| {
            l.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_session_start_holds_its_session_binding_at_the_transcripts_ingest_marker() {
    let mut p = Process::new();
    fs::write(transcript_path(&p, "s1"), "0123456789").unwrap();

    let ran = hook(&mut p, "SessionStart", |p| session_start(p, "s1", "fork"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(entries(&p), Vec::new());
    let held = held(&p);
    assert_eq!(held.len(), 1);
    let o = &held[0].observation;
    assert_eq!(
        (
            o.hook.as_str(),
            o.harness_session.as_str(),
            o.cwd.as_str(),
            o.offset,
            o.source.as_deref(),
            o.at,
            held[0].appended
        ),
        (
            "SessionStart",
            "s1",
            "/w/app",
            Some(10),
            Some("fork"),
            NOW,
            false
        )
    );
    assert_eq!(o.ancestry, Some((1, false)));
    assert_eq!(
        o.harness,
        Some(crate::tests::HARNESS),
        "its harness process, whose MCP server takes the session binding"
    );
    assert_eq!(
        markers(&p),
        Vec::<String>::new(),
        "its start marker cleared"
    );
}

#[test]
fn a_user_prompt_submit_keeps_only_the_prompt_id_and_a_prompt_commitment() {
    let mut p = Process::new();
    p.attended = true;

    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "deploy with AKIAIOSFODNN7EXAMPLE")
    });

    let held = held(&p);
    let o = &held[0].observation;
    assert_eq!(
        (
            o.prompt_id.as_deref(),
            o.attended,
            o.offset,
            o.ancestry,
            o.harness
        ),
        (Some("p1"), true, Some(0), None, None)
    );
    let commitment = store(&p).prompt_commitment("s1", "p1").unwrap().unwrap();
    let redacted = Redactor::new(&[])
        .unwrap()
        .0
        .redact_text("deploy with AKIAIOSFODNN7EXAMPLE")
        .text;
    assert_ne!(redacted, "deploy with AKIAIOSFODNN7EXAMPLE");
    assert_eq!(
        commit(&commitment.key, &json!(redacted)).unwrap(),
        commitment.commitment
    );
    assert!(stored(&p).contains("p1"), "the prompt id is kept");
    assert!(
        !stored(&p).contains("deploy with"),
        "no prompt text is kept"
    );
}

#[test]
fn while_a_settings_layer_fails_the_prompt_commitment_is_dropped_and_counted() {
    let mut p = Process::new();
    p.configure("[node\n");

    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "hi")
    });

    assert_eq!(held(&p).len(), 1, "the observation is kept");
    assert_eq!(store(&p).prompt_commitment("s1", "p1").unwrap(), None);
    assert_eq!(
        entries(&p),
        [(
            Some("prompt_commitment_dropped".into()),
            "prompt commitment dropped while a settings layer fails".into()
        )]
    );
}

#[test]
fn a_hook_input_failing_the_schema_is_rejected_audited_and_holds_nothing() {
    let mut p = Process::new();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input["session_id"] = json!(7);

    let ran = hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(
        entries(&p),
        [(
            Some("hook_input_rejected".into()),
            "hook input failed schema validation".into()
        )]
    );
    assert!(!p.parinn_home().join("store.db").exists());
}

#[test]
fn a_drifting_hook_input_is_audited_and_what_it_carries_still_held() {
    let mut p = Process::new();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input.as_object_mut().unwrap().remove("source");

    let ran = hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(
        entries(&p),
        [(
            Some("format_drift".into()),
            "format drift claude-code:2.1.296:SessionStart:missing:source".into()
        )]
    );
    assert_eq!(held(&p)[0].observation.source, None);
}

#[test]
fn a_drift_description_that_reaches_the_scan_limit_is_counted() {
    let mut p = Process::new();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    let key = format!("AIza{}", "a".repeat(35));
    input[key.repeat(5_000)] = json!(1);

    let ran = hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let counters: Vec<_> = entries(&p).into_iter().map(|e| e.0).collect();
    assert!(
        counters.contains(&Some("redaction_scan_limited".into())),
        "{counters:?}"
    );
}

#[test]
fn a_cwd_that_reaches_the_scan_limit_is_marked_and_counted() {
    let mut p = Process::new();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input["cwd"] = json!(format!("AIza{}", "a".repeat(35)).repeat(5_000));

    let ran = hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let counters: Vec<_> = entries(&p).into_iter().map(|e| e.0).collect();
    assert!(
        counters.contains(&Some("redaction_scan_limited".into())),
        "{counters:?}"
    );
    assert_eq!(held(&p)[0].observation.cwd, redaction::SCAN_LIMIT_MARKER);
}

#[test]
fn an_unknown_source_is_recorded_as_other() {
    let mut p = Process::new();

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "teleport")
    });

    assert_eq!(held(&p)[0].observation.source.as_deref(), Some("other"));
}

#[test]
fn a_transcript_path_outside_the_roots_is_refused_and_never_read() {
    let mut p = Process::new();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input["transcript_path"] = json!(p.parinn_home().join("store.db"));

    hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(
        entries(&p),
        [(
            Some("path_outside_allowed_roots".into()),
            "path outside allowed roots".into()
        )]
    );
    assert_eq!(held(&p)[0].observation.offset, None);
}

#[test]
fn a_transcript_path_below_a_file_cannot_be_read_and_is_counted_as_a_failure() {
    let mut p = Process::new();
    let file = transcript_path(&p, "s1");
    fs::write(&file, "x").unwrap();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input["transcript_path"] = json!(file.join("below.jsonl"));

    let (code, ..) = hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(code, 0);
    assert_eq!(
        entries(&p),
        [(
            Some("hook_failed".into()),
            "transcript path could not be read".into()
        )]
    );
    assert_eq!(held(&p)[0].observation.offset, None);
}

#[cfg(unix)]
#[test]
fn a_transcript_that_cannot_be_read_holds_no_offset_and_is_counted() {
    let mut p = Process::new();
    let path = transcript_path(&p, "s1");
    let dir = path.parent().unwrap().to_path_buf();
    fs::write(&path, "x").unwrap();
    crate::tests::set_mode(&dir, 0o300);

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    crate::tests::set_mode(&dir, 0o700);

    // As root every file can be read, so nothing fails there.
    let failed = entries(&p).contains(&(
        Some("hook_failed".into()),
        "transcript path could not be read".into(),
    ));
    assert_eq!(failed, held(&p)[0].observation.offset.is_none());
}

#[test]
fn a_permission_request_is_decoded_and_holds_nothing() {
    let mut p = Process::new();

    let ran = hook(&mut p, "PermissionRequest", |_| {
        json!({"session_id": "s1", "transcript_path": "/x", "tool_name": "Bash"}).to_string()
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(held(&p), Vec::new());
}

#[test]
fn a_permission_request_in_a_home_with_no_store_creates_none() {
    let mut p = Process::new();

    let ran = hook(&mut p, "PermissionRequest", |_| {
        json!({"session_id": "s1", "transcript_path": "/x", "tool_name": "Bash"}).to_string()
    });

    assert_eq!(ran.0, EXIT_OK);
    assert!(!p.parinn_home().join("store.db").exists());
}

#[test]
fn a_hook_input_without_a_session_holds_nothing() {
    let mut p = Process::new();

    hook(&mut p, "SessionStart", |_| {
        json!({"hook_event_name": "SessionStart"}).to_string()
    });

    assert_eq!(held(&p), Vec::new());
}

#[test]
fn a_store_that_cannot_open_is_counted_and_the_hook_answers_empty() {
    let mut p = Process::new();
    crate::tests::owner_only_dirs(&p.parinn_home().join("store.db"));

    let ran = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(
        entries(&p),
        [(
            Some("hook_failed".into()),
            "store could not be opened".into()
        )]
    );
}

#[test]
fn a_hook_handler_past_its_budget_answers_empty_audited_and_clears_its_marker() {
    let mut p = Process::new();
    p.hook_budget = Some(Duration::from_nanos(1));

    let ran = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let budget = entries(&p).into_iter().find(|(c, _)| c.is_some());
    assert_eq!(
        budget,
        Some((
            Some("hook_budget_exceeded".into()),
            "hook handler ran past its hook budget and answered empty".into()
        ))
    );
    assert_eq!(markers(&p), Vec::<String>::new());
}

/// Leaves a start marker named `name` holding `text` in `p`'s home.
fn leave_marker(p: &Process, name: &str, text: &str) {
    let dir = p.parinn_home().join(MARKERS);
    crate::tests::owner_only_dirs(&dir);
    fs::write(dir.join(name), text).unwrap();
    crate::tests::set_mode(&dir.join(name), 0o600);
}

#[test]
fn a_start_marker_left_past_its_harness_timeout_is_counted_once() {
    let mut p = Process::new();
    leave_marker(&p, "SessionStart.aa", &(NOW - 6).to_string());
    leave_marker(&p, "UserPromptSubmit.bb", &(NOW - 4).to_string());
    leave_marker(&p, "junk", "x");
    leave_marker(&p, ".SessionStart.cc", &(NOW - 60).to_string());

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s2", "startup")
    });

    let unfinished = entries(&p)
        .into_iter()
        .filter(|(c, _)| c.as_deref() == Some("hook_unfinished"))
        .count();
    assert_eq!(unfinished, 2, "the stale marker and the one without a time");
    let mut left = markers(&p);
    left.sort();
    assert_eq!(left, [".SessionStart.cc", "UserPromptSubmit.bb"]);
}

#[test]
fn parinn_status_and_the_mcp_server_as_it_starts_count_a_marker_left_behind() {
    let p = Process::new();
    leave_marker(&p, "PermissionRequest.aa", &(NOW - 31).to_string());
    assert_eq!(p.invoke(&["status"], &DEV).0, EXIT_OK);
    leave_marker(&p, "SessionStart.bb", &(NOW - 6).to_string());
    p.invoke(&["mcp"], &DEV);

    let unfinished = entries(&p)
        .into_iter()
        .filter(|(c, _)| c.as_deref() == Some("hook_unfinished"))
        .count();
    assert_eq!(unfinished, 2);
    assert_eq!(markers(&p), Vec::<String>::new());
}

/// Holds a `SessionStart` hook observation of `session` made at `at`.
fn hold_start(p: &Process, session: &str, at: u64) {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    home.create().unwrap();
    let observation = Observation {
        hook: "SessionStart".into(),
        harness_session: session.into(),
        transcript_path: "/t".into(),
        cwd: "/w".into(),
        offset: None,
        source: Some("startup".into()),
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at,
        worktree_match: None,
    };
    store(p).hold_observation(&observation, None).unwrap();
}

fn untaken(p: &Process) -> usize {
    entries(p)
        .into_iter()
        .filter(|(c, _)| c.as_deref() == Some("session_binding_not_taken"))
        .count()
}

#[test]
fn a_session_binding_no_mcp_server_took_within_30_s_is_counted_once() {
    let mut p = Process::new();
    hold_start(&p, "old", NOW - 31);
    hold_start(&p, "recent", NOW - 29);

    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "old", "p1", "hi")
    });
    assert_eq!(untaken(&p), 1);
    hook(&mut p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "old", "p2", "hi")
    });
    assert_eq!(untaken(&p), 1);

    p.now = NOW + 2;
    assert_eq!(p.invoke(&["status"], &DEV).0, EXIT_OK);
    assert_eq!(untaken(&p), 2, "parinn status counts the recent one later");
}

#[test]
fn parinn_ingest_counts_an_untaken_session_binding() {
    let p = Process::new();
    hold_start(&p, "old", NOW - 40);
    let path = p.transcript("{\"a\":1}\n");

    assert_eq!(p.invoke(&["ingest", "--path", &path], &DEV).0, EXIT_OK);

    assert_eq!(untaken(&p), 1);
}

/// A transcript of harness session `s1` in deployment mode
/// `interactive`, its prompt `p1` held unattended by the hook handlers,
/// whose two lines both carry `p1`: one matches, one conflicts.
fn prompt_matched_twice(p: &mut Process) -> PathBuf {
    p.configure("[node]\ndeployment_mode = \"interactive\"\n");
    let (accepted, _, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!(accepted, EXIT_OK, "{err}");
    hook(p, "SessionStart", |p| session_start(p, "s1", "startup"));
    hook(p, "UserPromptSubmit", |p| {
        user_prompt_submit(p, "s1", "p1", "hello")
    });
    let recorded = fs::read_to_string(
        testkit::repo_root()
            .join("testdata/claude-code/2.1.296/transcripts/rewind/1-before-rewind.jsonl"),
    )
    .unwrap();
    let typed: Value = recorded
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|l| l["promptSource"] == "typed")
        .unwrap();
    let line = |text: &str| {
        let mut line = typed.clone();
        line["message"]["content"] = json!(text);
        line["promptId"] = json!("p1");
        line["uuid"] = json!(text);
        line.to_string()
    };
    let path = transcript_path(p, "s1");
    fs::write(&path, format!("{}\n{}\n", line("hello"), line("again"))).unwrap();

    path
}

#[test]
fn ingest_matches_a_prompt_and_counts_a_conflict_and_a_missing_attended_mark() {
    let mut p = Process::new();
    let path = prompt_matched_twice(&mut p);

    let (code, _, err) = p.invoke(&["ingest", "--path", &path.display().to_string()], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let counted: Vec<Option<String>> = audited(&p).into_iter().map(|e| e.counter).collect();
    for counter in ["prompt_match_conflicts", "harness_session_not_attended"] {
        assert!(
            counted.contains(&Some(counter.to_owned())),
            "{counter}: {counted:?}"
        );
    }
}

#[test]
fn a_held_fork_is_read_again_once_its_owner_is_ingested() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| session_start(p, "fork", "fork"));
    let numbered = |session: &str| -> String {
        (1..=3)
            .map(|n| {
                format!(
                    "{}\n",
                    json!({"type": "x", "uuid": format!("u{n}"), "sessionId": session})
                )
            })
            .collect()
    };
    let (parent, fork) = (transcript_path(&p, "parent"), transcript_path(&p, "fork"));
    fs::write(&parent, numbered("parent")).unwrap();
    fs::write(&fork, numbered("fork")).unwrap();
    let shown = |path: &PathBuf| path.display().to_string();

    p.invoke(&["ingest", "--path", &shown(&fork)], &DEV);
    let held_first = store(&p)
        .source(&fs::canonicalize(&fork).unwrap().to_string_lossy())
        .unwrap()
        .unwrap()
        .held_since;
    p.invoke(&["ingest", "--path", &shown(&parent)], &DEV);

    assert!(held_first.is_some());
    let after = store(&p)
        .source(&fs::canonicalize(&fork).unwrap().to_string_lossy())
        .unwrap()
        .unwrap();
    assert_eq!(after.held_since, None, "released by the re-read");
}

#[test]
fn a_hanging_handler_answers_empty_by_its_budget() {
    let mut p = Process::new();
    p.hook_hangs = true;
    p.hook_budget = Some(Duration::from_millis(200));

    let ran = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(
        entries(&p),
        [(
            Some("hook_budget_exceeded".into()),
            "hook handler ran past its hook budget and answered empty".into()
        )]
    );
    assert_eq!(markers(&p), Vec::<String>::new());
}

#[test]
fn the_working_directory_and_transcript_path_are_redacted_before_they_are_held() {
    let mut p = Process::new();
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input["cwd"] = json!("/w/AKIAIOSFODNN7EXAMPLE");

    hook(&mut p, "SessionStart", |_| input.to_string());

    let held = held(&p);
    assert_eq!(held[0].observation.cwd, "/w/[REDACTED:aws_access_key]");
    assert!(stored(&p).contains("/w/[REDACTED:aws_access_key]"));
    assert!(!stored(&p).contains("AKIAIOSFODNN7EXAMPLE"));
}

#[test]
fn the_principals_redaction_patterns_redact_what_a_hook_holds() {
    let mut p = Process::new();
    p.configure("[redaction]\nextra_patterns = [\"ACME-[0-9]{8}\"]\n");
    let mut input: Value = serde_json::from_str(&session_start(&p, "s1", "startup")).unwrap();
    input["cwd"] = json!("/w/ACME-12345678");

    hook(&mut p, "SessionStart", |_| input.to_string());

    assert_eq!(held(&p)[0].observation.cwd, "/w/[REDACTED:extra_pattern_1]");
}

#[test]
fn a_hook_handler_leaves_the_stores_log_to_the_next_opener() {
    let mut p = Process::new();

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    let log = fs::metadata(p.parinn_home().join("store.db-wal")).unwrap();
    assert!(log.len() > 0, "its commit is in the log, not checkpointed");
    assert_eq!(held(&p).len(), 1, "the next opener reads what it held");
}

/// What the redaction rules `redactor` leave of `text`.
fn redacted_by(redactor: Option<Redactor>, text: &str) -> Option<String> {
    redactor.map(|r| r.redact_text(text).text)
}

#[test]
fn redaction_rules_compiled_for_the_patterns_in_force_are_kept_else_built_again() {
    let patterns = vec!["ACME-[0-9]{8}".to_owned()];
    let without = || Redactor::new(&[]).ok().map(|(r, _)| r);
    let text = "id ACME-12345678";

    let kept = redactor_for(&patterns, Some((patterns.clone(), without())));
    let other = redactor_for(&patterns, Some((Vec::new(), without())));
    let failed = redactor_for(&patterns, Some((patterns.clone(), None)));
    let unsent = redactor_for(&patterns, None);

    // Built for `patterns`, the compiled rules are kept as they are.
    assert_eq!(redacted_by(kept, text).as_deref(), Some(text));
    let built = Some("id [REDACTED:extra_pattern_1]");
    assert_eq!(redacted_by(other, text).as_deref(), built);
    assert_eq!(redacted_by(failed, text).as_deref(), built);
    assert_eq!(redacted_by(unsent, text).as_deref(), built);
}

#[test]
fn redaction_rules_compile_on_a_thread_that_sends_them_with_their_patterns() {
    let patterns = vec!["ACME-[0-9]{8}".to_owned()];

    let (built_for, redactor) = compile(patterns.clone())
        .recv_timeout(Duration::from_secs(30))
        .unwrap();

    assert_eq!(built_for, patterns);
    assert_eq!(
        redacted_by(redactor, "id ACME-12345678").as_deref(),
        Some("id [REDACTED:extra_pattern_1]")
    );
}

#[test]
fn a_store_a_stopped_hook_handler_made_no_schema_in_reads_as_holding_nothing() {
    let p = Process::new();
    crate::tests::owner_only_dirs(&p.parinn_home());
    let store = p.parinn_home().join("store.db");
    fs::write(&store, "").unwrap();
    crate::tests::set_mode(&store, 0o600);

    let (code, out, err) = p.invoke(&["status"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.contains("home: "), "{out}");
}

#[test]
fn a_source_names_only_a_known_start_and_a_budget_parses_as_milliseconds() {
    for source in SOURCES {
        assert_eq!(source_name(source), source);
    }
    assert_eq!(source_name("x"), "other");
    assert_eq!(budget_override(Some("75")), Some(Duration::from_millis(75)));
    assert_eq!(budget_override(Some("x")), None);
    assert_eq!(budget_override(None), None);
}

#[test]
fn a_transcript_size_that_cannot_be_read_is_none_and_counted() {
    let p = Process::new();
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    home.create().unwrap();
    let sources = Sources {
        configuration: p.dir.path().join("configuration.toml"),
        repository: None,
        managed: p.dir.path().join("managed"),
        running: configuration::source::OsUser::Known(u32::MAX),
    };
    let job = Job {
        hook: Hook::SessionStart,
        text: String::new(),
        home: None,
        os_home: None,
        now: NOW,
        attended: false,
        ancestry: || None,
        panics: false,
        hangs: false,
        user_git: None,
        deadline: now_instant(),
    };
    let recording = Recording::new(&job, &home, &sources);

    assert_eq!(recording.size(Ok(7)), Some(7));
    assert_eq!(recording.size(Err(io::ErrorKind::NotFound.into())), Some(0));
    assert_eq!(entries(&p), Vec::new());
    assert_eq!(
        recording.size(Err(io::ErrorKind::PermissionDenied.into())),
        None
    );
    assert_eq!(
        entries(&p),
        [(
            Some("hook_failed".into()),
            "transcript path could not be read".into()
        )]
    );
}

#[test]
fn a_hook_observation_the_store_cannot_hold_is_counted_and_the_hook_answers_empty() {
    let mut p = Process::new();
    hold_start(&p, "old", NOW - 31);
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch("DROP TABLE hook_observations").unwrap();
    drop(conn);

    let ran = hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(
        entries(&p),
        [(
            Some("hook_failed".into()),
            "hook observation could not be held".into()
        )],
        "no untaken session binding is counted from a store that cannot list them"
    );
}

#[test]
fn session_bindings_a_store_cannot_list_are_left_uncounted() {
    let p = Process::new();
    hold_start(&p, "old", NOW - 31);
    let mut store = store(&p);
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch("DROP TABLE hook_observations")
        .unwrap();
    let audits = std::cell::Cell::new(0);

    count_untaken(&mut store, NOW, &|_| audits.set(audits.get() + 1));

    assert_eq!(audits.get(), 0);
}

#[test]
fn a_prompt_input_without_its_prompt_has_no_prompt_commitment() {
    let input = HookInput {
        session_id: Some("s1".into()),
        prompt_id: Some("p1".into()),
        ..HookInput::default()
    };
    let redactor = Redactor::new(&[]).unwrap().0;

    assert_eq!(committed(&input, &redactor), None);
}

#[test]
fn ingest_says_which_prompt_match_it_cannot_audit() {
    let mut p = Process::new();
    let path = prompt_matched_twice(&mut p);
    // Nothing was audited yet, so a file takes the audit log's place.
    let audit_dir = p.parinn_home().join("audit");
    fs::write(&audit_dir, "").unwrap();
    crate::tests::set_mode(&audit_dir, 0o600);

    let (_, _, err) = p.invoke(&["ingest", "--path", &path.display().to_string()], &DEV);

    assert!(
        err.contains("parinn ingest: audit a prompt match: "),
        "{err}"
    );
}

#[test]
fn an_untaken_session_binding_says_whether_any_mcp_server_ever_took_one() {
    let p = Process::new();
    hold_start(&p, "old", NOW - 31);
    let mut store = store(&p);
    let details = std::cell::RefCell::new(Vec::new());
    let say = |o: &Occurrence| {
        if let Occurrence::Degraded { detail, .. } = o {
            details.borrow_mut().push(*detail);
        }
    };

    count_untaken(&mut store, NOW, &say);
    // A server took a binding since; the next untaken one is not the first.
    hold_start(&p, "taken", NOW - 40);
    store.take_bindings(0).unwrap();
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE hook_observations SET taken = 1 WHERE harness_session = 'taken'",
            [],
        )
        .unwrap();
    hold_start(&p, "later", NOW - 31);
    count_untaken(&mut store, NOW, &say);

    assert_eq!(
        *details.borrow(),
        [
            "no MCP server has taken a session binding on this node",
            "no MCP server took the session binding within 30 s"
        ]
    );
}

/// A `Bash` tool call's hook input of `hook` in Claude Code 2.1.296's
/// recorded shape, in harness session `s1`, running `command`. Its
/// `cwd` names a directory the handler must not read.
fn tool_call(hook: &str, command: &str, background: bool) -> String {
    let mut input = json!({
        "session_id": "s1",
        "transcript_path": "/elsewhere/forged.jsonl",
        "cwd": "/elsewhere",
        "prompt_id": "42e901b2-9dbf-4f74-aa71-f03b443f2fee",
        "permission_mode": "default",
        "effort": {"level": "medium"},
        "hook_event_name": hook,
        "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Run a check"},
        "tool_use_id": "toolu_1",
    });
    if background {
        input["tool_input"]["run_in_background"] = json!(true);
    }
    if hook == "PostToolUse" {
        input["tool_response"] = json!({"stdout": "", "stderr": "", "interrupted": false,
            "isImage": false, "noOutputExpected": false});
        input["duration_ms"] = json!(28);
    }
    input.to_string()
}

/// The command `plan` gives for the check `fmt` of the tests' clone.
fn fmt_check() -> String {
    tool_call::tests::World::command(tool_call::tests::LIST, "fmt", None)
}

/// A clone in the test's home, and `s1`'s session binding naming it,
/// taken by its MCP server; its transcript holds `transcript` bytes.
fn bound_clone(p: &mut Process, transcript: &str) -> PathBuf {
    let repo = tool_call::tests::clone_in(p.dir.path());
    fs::write(transcript_path(p, "s1"), transcript).unwrap();
    let start = json!({
        "session_id": "s1",
        "transcript_path": transcript_path(p, "s1"),
        "cwd": repo,
        "hook_event_name": "SessionStart",
        "source": "startup",
    })
    .to_string();
    hook(p, "SessionStart", |_| start);
    store(p).take_bindings(crate::tests::HARNESS).unwrap();
    repo
}

/// The worktree matches the store holds, with the offset of each.
fn matches_held(p: &Process) -> Vec<(store::WorktreeMatch, Option<u64>)> {
    held(p)
        .into_iter()
        .filter_map(|h| Some((h.observation.worktree_match?, h.observation.offset)))
        .collect()
}

#[test]
fn a_bash_call_that_is_no_planned_checks_records_nothing_and_writes_nothing() {
    let mut p = Process::new();
    let listed = fmt_check();
    for (hook_name, command) in [
        ("PreToolUse", "cargo fmt".to_owned()),
        ("PostToolUse", "echo hi".to_owned()),
        ("PreToolUse", format!("{listed} && rm -rf /")),
    ] {
        let ran = hook(&mut p, hook_name, |_| tool_call(hook_name, &command, false));

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()), "{command}");
    }
    assert!(
        !p.parinn_home().join("store.db").exists(),
        "no store opened"
    );
    assert_eq!(entries(&p), Vec::new());
    assert_eq!(markers(&p), Vec::<String>::new());
}

#[test]
fn a_planned_checks_call_records_a_worktree_match_before_and_after_it() {
    let mut p = Process::new();
    let repo = bound_clone(&mut p, "0123456789");
    let head = tool_call::tests::git(p.dir.path(), &repo, &["rev-parse", "HEAD"]);
    let tree = tool_call::tests::git(p.dir.path(), &repo, &["rev-parse", "HEAD^{tree}"]);

    let before = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    fs::write(transcript_path(&p, "s1"), "0123456789abc").unwrap();
    fs::write(repo.join("src/lib.rs"), "changed").unwrap();
    let after = hook(&mut p, "PostToolUse", |_| {
        tool_call("PostToolUse", &fmt_check(), false)
    });

    for ran in [before, after] {
        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let found = |side, state| store::WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side,
        commit: Some(head.clone()),
        tree: Some(tree.clone()),
        state,
    };
    assert_eq!(
        matches_held(&p),
        [
            (
                found(store::Side::Before, store::WorktreeState::Matches),
                Some(10)
            ),
            (
                found(store::Side::After, store::WorktreeState::Differs),
                Some(13)
            ),
        ]
    );
    let held = held(&p);
    let o = &held.last().unwrap().observation;
    assert_eq!(
        (
            o.hook.as_str(),
            o.harness_session.as_str(),
            o.cwd.as_str(),
            o.prompt_id.as_ref()
        ),
        ("PostToolUse", "s1", "", None),
        "no path but the binding's transcript, and no command"
    );
    assert_eq!(
        o.transcript_path,
        transcript_path(&p, "s1").display().to_string()
    );
    assert!(
        !stored(&p).contains("cargo fmt"),
        "the command is never kept"
    );
    assert_eq!(entries(&p), Vec::new());
    assert_eq!(markers(&p), Vec::<String>::new());
}

#[test]
fn a_planned_checks_call_with_no_session_binding_or_in_the_background_is_unknown() {
    let mut p = Process::new();
    tool_call::tests::clone_in(p.dir.path());

    let unbound = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    bound_clone_again(&mut p);
    let background = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), true)
    });

    for ran in [unbound, background] {
        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let held = matches_held(&p);
    assert_eq!(held.len(), 2);
    for (m, _) in &held {
        assert_eq!(
            (m.state, &m.commit, &m.tree),
            (store::WorktreeState::Unknown, &None, &None)
        );
    }
    assert_eq!(held[0].1, None, "no binding names its transcript");
    assert_eq!(
        entries(&p),
        [
            (
                Some("worktree_match_unknown".into()),
                "worktree match unknown: no session binding an MCP server took names the worktree"
                    .into()
            ),
            (
                Some("worktree_match_unknown".into()),
                "worktree match unknown: the call runs in the background".into()
            ),
        ]
    );
}

/// Binds `s1` to the clone already in the test's home.
fn bound_clone_again(p: &mut Process) {
    let repo = p.dir.path().join("w").join("app");
    let start = json!({
        "session_id": "s1",
        "transcript_path": transcript_path(p, "s1"),
        "cwd": repo,
        "hook_event_name": "SessionStart",
        "source": "startup",
    })
    .to_string();
    hook(p, "SessionStart", |_| start);
    store(p).take_bindings(crate::tests::HARNESS).unwrap();
}

#[test]
fn a_list_path_that_leaves_the_repository_is_audited_and_records_nothing() {
    let mut p = Process::new();
    bound_clone(&mut p, "");
    let command = fmt_check().replace(".parinn/checks", "../../etc/checks");

    let ran = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &command, false)
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(matches_held(&p), Vec::new());
    assert_eq!(
        entries(&p),
        [(
            Some("path_outside_allowed_roots".into()),
            "list of checks path outside the repository".into()
        )]
    );
}

#[test]
fn a_store_that_cannot_hold_the_match_is_audited_and_the_hook_still_answers_empty() {
    for (break_it, detail) in [
        (
            "DROP TABLE hook_observations",
            "session binding could not be read",
        ),
        (
            "CREATE VIEW worktree_matches AS SELECT 0 AS observation, NULL AS tool_use_id, \
             NULL AS side, NULL AS commit_id, NULL AS tree_id, NULL AS state WHERE 0",
            "worktree match could not be held",
        ),
    ] {
        let mut p = Process::new();
        bound_clone(&mut p, "");
        rusqlite::Connection::open(p.parinn_home().join("store.db"))
            .unwrap()
            .execute_batch(break_it)
            .unwrap();

        let ran = hook(&mut p, "PreToolUse", |_| {
            tool_call("PreToolUse", &fmt_check(), false)
        });

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
        assert_eq!(entries(&p), [(Some("hook_failed".into()), detail.into())]);
    }
}

#[test]
fn a_tool_call_handler_that_panics_or_meets_bad_input_writes_nothing_and_exits_0() {
    let mut p = Process::new();
    p.hook_panics = true;
    let panicked = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    p.hook_panics = false;
    let malformed = hook(&mut p, "PostToolUse", |_| "not json".to_owned());
    let invalid = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false).replace("toolu_1", "toolu/1")
    });

    for ran in [panicked, malformed, invalid] {
        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let counters: Vec<Option<String>> = entries(&p).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        counters,
        [
            Some("hook_panicked".into()),
            Some("hook_rejected".into()),
            Some("hook_input_rejected".into())
        ]
    );
}
