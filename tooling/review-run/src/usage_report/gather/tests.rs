use std::fs;

use testkit::TempDir;

use super::*;

fn put(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn log(cwd: &str, reads: &[&str], search: Option<&str>) -> String {
    let mut lines = vec![format!(
        r#"{{"type":"system","subtype":"init","cwd":"{cwd}"}}"#
    )];
    for (at, path) in reads.iter().enumerate() {
        lines.push(format!(
            r#"{{"type":"assistant","message":{{"id":"m{at}","model":"claude-haiku-5-5","usage":{{"output_tokens":1}},"content":[{{"type":"tool_use","id":"r{at}","name":"Read","input":{{"file_path":"{path}"}}}}]}}}}"#
        ));
    }
    if let Some(path) = search {
        lines.push(format!(
            r#"{{"type":"assistant","message":{{"id":"s","model":"claude-haiku-5-5","content":[{{"type":"tool_use","id":"g","name":"Grep","input":{{"path":"{path}","pattern":"x"}}}}]}}}}"#
        ));
    }
    lines.push(
        r#"{"type":"result","subtype":"success","result":"ok","total_cost_usd":0.25,"num_turns":4,"duration_ms":1500,"modelUsage":{"claude-haiku-5-5":{"inputTokens":3,"outputTokens":9,"cacheReadInputTokens":100,"cacheCreationInputTokens":30,"cacheCreationEphemeral5mInputTokens":10,"cacheCreationEphemeral1hInputTokens":20,"costUSD":0.25}}}"#
            .to_owned(),
    );

    lines.join("\n") + "\n"
}

#[test]
fn a_log_s_name_says_its_agent_part_and_attempt() {
    let stem = |f: &str| stem(f).map(|s| (s.agent, s.part, s.attempt));
    let want = |a: &str, p: Option<usize>, t: &str| Some((a.to_owned(), p, t.to_owned()));

    assert_eq!(stem("lang-rust.jsonl"), want("lang-rust", None, "final"));
    assert_eq!(stem("srs-pin.2.jsonl"), want("srs-pin", Some(2), "final"));
    assert_eq!(
        stem("lang-rust.first.jsonl"),
        want("lang-rust", None, "first")
    );
    assert_eq!(
        stem("srs-pin.1.second.jsonl"),
        want("srs-pin", Some(1), "second")
    );
    assert_eq!(
        stem("review-code.asked.jsonl"),
        want("review-code", None, "asked")
    );
    assert_eq!(
        stem("review-code.skipped.jsonl"),
        want("review-code", None, "skipped")
    );
    assert_eq!(stem("lang-rust.stderr"), None);
    assert_eq!(stem(".jsonl"), None);
}

#[test]
fn each_log_is_a_run_with_its_tier_model_usage_and_cost() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "review/logs/lang-rust.jsonl",
        &log("", &[], None),
    );
    put(
        dir.path(),
        "review/logs/lang-rust.first.jsonl",
        &log("", &[], None),
    );
    put(
        dir.path(),
        "review/logs/review-code.jsonl",
        &log("", &[], None),
    );
    put(dir.path(), "review/logs/lang-rust.stderr", "noise");
    let mut notes = Vec::new();

    let runs = runs(dir.path(), &mut notes);

    assert!(notes.is_empty());
    let names: Vec<_> = runs
        .iter()
        .map(|r| (&*r.agent, &*r.tier, &*r.attempt))
        .collect();
    assert_eq!(
        names,
        [
            ("lang-rust", "specialist", "first"),
            ("lang-rust", "specialist", "final"),
            ("review-code", "generalist", "final"),
        ]
    );
    let run = &runs[1];
    assert_eq!((run.turns, run.duration_ms), (4, 1500));
    assert_eq!(run.outcome, "success");
    // No call is in the log: the result's model stands.
    assert_eq!(run.model, "claude-haiku-5-5");
    let m = &run.models[0];
    assert_eq!((m.input_tokens, m.output_tokens), (3, 9));
    assert_eq!(
        (m.cache_read_input_tokens, m.cache_creation_input_tokens),
        (100, 30)
    );
    assert_eq!(
        (
            m.cache_creation_ephemeral_5m_input_tokens,
            m.cache_creation_ephemeral_1h_input_tokens
        ),
        (10, 20)
    );
    assert!((m.cost_usd - 0.25).abs() < 1e-9);
    assert!((m.class_cost.total() - 0.25).abs() < 1e-9);
}

#[test]
fn a_missing_log_directory_and_an_unreadable_log_are_notes() {
    let dir = TempDir::new().unwrap();
    let mut notes = Vec::new();
    assert!(runs(dir.path(), &mut notes).is_empty());
    assert_eq!(notes.len(), 1);
    assert!(notes[0].starts_with("no run logs under"));

    // A directory named like a log cannot be read as one.
    fs::create_dir_all(dir.path().join("review/logs/lang-json.jsonl")).unwrap();
    let mut notes = Vec::new();
    assert!(runs(dir.path(), &mut notes).is_empty());
    assert!(notes[0].starts_with("read lang-json.jsonl"));
}

#[test]
fn what_an_agent_was_handed_and_read_is_sized_from_the_work_directory() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    put(dir.path(), "review/context/review-code.md", "unused");
    put(dir.path(), "review/bundle.md", "0123456789");
    put(dir.path(), "review/reports/lang-rust.md", "abcde");
    put(dir.path(), "review/context/lang-rust.md", "12345678");
    put(dir.path(), "review/diffs/lang-rust.md", "x");
    put(dir.path(), "review/diffs/lang-rust.diff", "1234");
    put(dir.path(), "review/diffs/srs-pin.2.diff", "123456");
    let generalist = log(
        &root,
        &[
            "review/bundle.md",
            &format!("{root}/review/reports/lang-rust.md"),
            "review/bundle.md",
            "../outside",
            "/elsewhere/file",
        ],
        Some("review"),
    );
    put(dir.path(), "review/logs/review-code.jsonl", &generalist);
    assert_eq!(
        super::model_of(&log::parse(&generalist)),
        "claude-haiku-5-5"
    );
    put(
        dir.path(),
        "review/logs/lang-rust.jsonl",
        &log("", &["./review/context/lang-rust.md"], None),
    );
    put(
        dir.path(),
        "review/logs/srs-pin.2.jsonl",
        &log("", &[], None),
    );
    let mut notes = Vec::new();

    let runs = runs(dir.path(), &mut notes);

    let by = |agent: &str| runs.iter().find(|r| r.agent == agent).unwrap();
    let h = &by("review-code").handed;
    assert_eq!(
        (
            h.context_bytes,
            h.diff_bytes,
            h.bundle_bytes,
            h.reports_bytes
        ),
        (6, 0, 10, 5)
    );
    let h = &by("lang-rust").handed;
    assert_eq!(
        (
            h.context_bytes,
            h.diff_bytes,
            h.bundle_bytes,
            h.reports_bytes
        ),
        (8, 4, 0, 0)
    );
    assert_eq!(h.total(), 12);
    assert_eq!(by("srs-pin").handed.diff_bytes, 6);
    let files: Vec<_> = by("review-code")
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.tool.as_str(), f.count, f.bytes))
        .collect();
    assert_eq!(files[0], ("review/bundle.md", "read", 2, 10));
    assert!(files.contains(&("../outside", "read", 1, 0)));
    assert!(files.contains(&("/elsewhere/file", "read", 1, 0)));
    // A directory has no size of its own.
    assert!(files.contains(&("review", "search", 1, 0)));
}

#[test]
fn the_review_s_wall_time_is_the_run_list_header_s_end_less_its_start() {
    let dir = TempDir::new().unwrap();
    let mut notes = Vec::new();
    assert_eq!(wall_ms(dir.path(), &mut notes), None);
    assert!(notes[0].starts_with("wall time unknown: read review/agent-runs.jsonl"));
    put(
        dir.path(),
        "review/agent-runs.jsonl",
        "{\"review\":{\"started\":1000,\"finished\":4500}}\n{}\n",
    );
    let mut notes = Vec::new();
    assert_eq!(wall_ms(dir.path(), &mut notes), Some(3500));
    assert!(notes.is_empty());
    for (text, why) in [
        (
            "{\"review\":{\"started\":9,\"finished\":4}}\n",
            "names no start before its end",
        ),
        ("{\"review\":{}}\n", "names no start before its end"),
        ("", "it is empty"),
        ("{\n", "its header"),
    ] {
        put(dir.path(), "review/agent-runs.jsonl", text);
        let mut notes = Vec::new();
        assert_eq!(wall_ms(dir.path(), &mut notes), None);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains(why), "{notes:?}");
    }
}

#[test]
fn an_agent_the_dispatch_never_names_is_a_consultant_and_a_log_without_a_directory_uses_the_work_directory()
 {
    let dir = TempDir::new().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    put(dir.path(), "review/bundle.md", "0123");
    // No system line names the run's directory, so its absolute paths are
    // taken from the work directory.
    let text = log("", &[&format!("{root}/review/bundle.md")], None)
        .lines()
        .skip(1)
        .collect::<Vec<_>>()
        .join("\n");
    put(dir.path(), "review/logs/persona-agent.jsonl", &text);

    let runs = runs(dir.path(), &mut Vec::new());

    assert_eq!(runs[0].tier, "consultant");
    assert_eq!(runs[0].files[0].bytes, 4);
}

#[test]
fn a_size_that_cannot_be_read_is_a_note_and_a_missing_file_or_a_directory_is_not() {
    let dir = TempDir::new().unwrap();
    // `review/context` is a file, so nothing under it can be sized.
    put(dir.path(), "review/context", "x");
    put(dir.path(), "review/bundle.md", "0123");
    let mut notes = Vec::new();

    assert_eq!(size(dir.path(), "review/bundle.md", &mut notes), 4);
    assert_eq!(size(dir.path(), "review/gone.md", &mut notes), 0);
    assert_eq!(size(dir.path(), "review", &mut notes), 0);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        size(dir.path(), "review/context/lang-rust.md", &mut notes),
        0
    );
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].starts_with("size of \"review/context/lang-rust.md\" unread, counted as 0 bytes:"),
        "{notes:?}"
    );
}

#[test]
fn a_run_handed_or_reading_a_file_that_cannot_be_sized_is_a_note() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "review/context", "x");
    put(dir.path(), "review/bundle.md", "0123");
    put(
        dir.path(),
        "review/logs/lang-rust.jsonl",
        &log("", &["review/bundle.md/inside"], None),
    );
    let mut notes = Vec::new();

    let runs = runs(dir.path(), &mut notes);

    assert_eq!(runs.len(), 1);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("review/context/lang-rust.md"))
    );
    assert!(notes.iter().any(|n| n.contains("review/bundle.md/inside")));
}

#[test]
fn a_log_whose_name_is_not_text_is_a_note() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "review/logs/lang-rust.jsonl",
        &log("", &[], None),
    );
    let bad = dir
        .path()
        .join("review/logs")
        .join(OsString::from_vec(vec![0x6c, 0xff, b'.', b'j']));
    fs::write(bad, "x").unwrap();
    let mut notes = Vec::new();

    let runs = runs(dir.path(), &mut notes);

    assert_eq!(runs.len(), 1);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("not text"));
}

#[test]
fn a_run_s_model_is_the_main_thread_s_and_only_without_one_the_first_in_usage_order() {
    let mut log = log::parse(&log("", &[], None));
    log.usage
        .insert("claude-aaa-1".to_owned(), Usage::default());
    log.resolved_model = "claude-zzz-9".to_owned();
    assert_eq!(model_of(&log), "claude-zzz-9");

    log.resolved_model.clear();
    assert_eq!(model_of(&log), "claude-aaa-1");
}

#[test]
fn a_path_an_agent_chose_is_quoted_and_cut_in_the_note_that_names_it() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "review/bundle.md", "0123");
    let path = format!("review/bundle.md/line\nbreak-{}", "x".repeat(300));
    let mut notes = Vec::new();

    assert_eq!(size(dir.path(), &path, &mut notes), 0);

    assert_eq!(notes.len(), 1);
    assert!(!notes[0].contains('\n'), "{notes:?}");
    assert!(notes[0].contains("line\\nbreak"), "{notes:?}");
    assert!(notes[0].contains("...\" unread"), "{notes:?}");
    assert!(notes[0].len() < 260, "{notes:?}");
}

#[test]
fn paths_outside_the_work_directory_are_one_counted_note_for_the_run() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "review/logs/lang-rust.jsonl",
        &log(
            "",
            &["../outside", "/elsewhere/file", "review/bundle.md"],
            None,
        ),
    );
    let mut notes = Vec::new();

    runs(dir.path(), &mut notes);

    assert_eq!(
        notes,
        [
            "\"lang-rust\": 2 path(s) read or searched outside the work directory, counted as 0 bytes"
        ]
    );
}

#[test]
fn the_question_a_generalist_is_asked_once_more_is_handed_no_bundle() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), BUNDLE, "a bundle");
    for file in ["review-code.jsonl", "review-code.asked.jsonl"] {
        put(
            dir.path(),
            &format!("review/logs/{file}"),
            &log("/w", &[], None),
        );
    }

    let runs = runs(dir.path(), &mut Vec::new());

    let handed: Vec<_> = runs
        .iter()
        .map(|r| (r.attempt.as_str(), r.handed.bundle_bytes))
        .collect();
    assert_eq!(handed, [("asked", 0), ("final", 8)]);
}
