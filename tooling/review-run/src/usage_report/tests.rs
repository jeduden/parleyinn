use std::fs;

use testkit::TempDir;

use super::*;

fn put(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn result(model: &str, cost: f64, out: u64, cache_read: u64) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","result":"ok","total_cost_usd":{cost},"num_turns":2,"duration_ms":2000,"modelUsage":{{"{model}":{{"inputTokens":10,"outputTokens":{out},"cacheReadInputTokens":{cache_read},"cacheCreationInputTokens":40,"cacheCreationEphemeral5mInputTokens":10,"cacheCreationEphemeral1hInputTokens":30,"costUSD":{cost}}}}}}}
"#
    )
}

/// A review: two specialists, a generalist and a retried specialist.
fn review(dir: &Path) {
    put(
        dir,
        "review/logs/lang-rust.jsonl",
        &result("claude-haiku-5-5", 0.2, 100, 1000),
    );
    put(
        dir,
        "review/logs/lang-rust.first.jsonl",
        &result("claude-haiku-5-5", 0.05, 10, 100),
    );
    put(
        dir,
        "review/logs/lang-toml.jsonl",
        &result("claude-haiku-5-5", 0.1, 50, 500),
    );
    put(
        dir,
        "review/logs/review-code.jsonl",
        &result("claude-sonnet-5-5", 1.0, 400, 5000),
    );
    put(dir, "review/context/lang-rust.md", "PIN-02 a\n");
    put(dir, "review/context/lang-toml.md", "PIN-02 a\n");
    put(dir, "review/bundle.md", "0123456789");
    put(
        dir,
        "review/agent-runs.jsonl",
        "{\"review\":{\"started\":0,\"finished\":60000}}\n",
    );
}

#[test]
fn the_round_s_cost_tiers_models_and_classes_add_up() {
    let dir = TempDir::new().unwrap();
    review(dir.path());

    let r = collect(dir.path(), 1.5);

    assert!(r.notes.is_empty(), "{:?}", r.notes);
    assert!((r.total_cost_usd - 1.35).abs() < 1e-9);
    assert_eq!((r.cap_usd, r.spent_before_usd), (5.0, 1.5));
    assert_eq!((r.agents_run, r.runs.len()), (3, 4));
    assert_eq!((r.wall_ms, r.agent_ms), (Some(60_000), 8000));
    // The dearest run first.
    let order: Vec<_> = r
        .runs
        .iter()
        .map(|x| (x.agent.as_str(), x.attempt.as_str()))
        .collect();
    assert_eq!(
        order,
        [
            ("review-code", "final"),
            ("lang-rust", "final"),
            ("lang-toml", "final"),
            ("lang-rust", "first")
        ]
    );
    let tiers: Vec<_> = r.tiers.iter().map(|t| (t.tier.as_str(), t.runs)).collect();
    assert_eq!(tiers, [("generalist", 1), ("specialist", 3)]);
    assert!((r.class_cost.total() - 1.35).abs() < 1e-9);
    assert!((r.tiers.iter().map(|t| t.class_cost.total()).sum::<f64>() - 1.35).abs() < 1e-9);
    assert_eq!(r.tokens.cache_read, 6600);
    assert_eq!(r.tokens.output, 560);
    let models: Vec<_> = r
        .models
        .iter()
        .map(|m| (m.model.as_str(), m.output_tokens))
        .collect();
    assert_eq!(
        models,
        [("claude-sonnet-5-5", 400), ("claude-haiku-5-5", 160)]
    );
    assert_eq!(r.duplication.ids_repeated, 1);
    assert_eq!(r.duplication.bundle_bytes, 10);
}

#[test]
fn tokens_split_by_lifetime_and_an_unsplit_cache_write_counts_as_five_minutes() {
    let mut m = ModelUse {
        cache_creation_input_tokens: 40,
        cache_creation_ephemeral_5m_input_tokens: 10,
        cache_creation_ephemeral_1h_input_tokens: 30,
        input_tokens: 1,
        output_tokens: 2,
        cache_read_input_tokens: 3,
        ..ModelUse::default()
    };
    let t = m.tokens();
    assert_eq!((t.cache_write_5m, t.cache_write_1h), (10, 30));
    assert_eq!((t.fresh_input, t.output, t.cache_read), (1, 2, 3));
    assert_eq!(t.total(), 46);

    m.cache_creation_ephemeral_5m_input_tokens = 0;
    m.cache_creation_ephemeral_1h_input_tokens = 0;
    let t = m.tokens();
    assert_eq!((t.cache_write_5m, t.cache_write_1h), (40, 0));
}

#[test]
fn a_model_s_cost_is_shared_over_its_classes_by_price_ratio() {
    let m = ModelUse {
        input_tokens: 100,
        output_tokens: 20,
        cache_read_input_tokens: 1000,
        cost_usd: 3.0,
        ..ModelUse::default()
    };

    let c = m.share_cost();

    // 100 + 100 + 100 weighted units: one dollar each.
    assert!((c.fresh_input - 1.0).abs() < 1e-9);
    assert!((c.output - 1.0).abs() < 1e-9);
    assert!((c.cache_read - 1.0).abs() < 1e-9);
    assert_eq!(c.cache_write_5m, 0.0);
    assert_eq!(ModelUse::default().share_cost(), Classes::default());
    let list: Vec<_> = c.list().iter().map(|(name, _)| *name).collect();
    assert_eq!(list[0], "fresh input");
    assert_eq!(list[4], "output");
}

#[test]
fn a_review_with_no_logs_reports_the_failure_to_read_them() {
    let dir = TempDir::new().unwrap();

    let r = collect(dir.path(), 0.0);

    assert_eq!(r.runs.len(), 0);
    assert_eq!(r.total_cost_usd, 0.0);
    assert_eq!(r.wall_ms, None);
    assert_eq!(r.notes.len(), 2, "{:?}", r.notes);
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn the_command_is_found_past_the_summary_flag() {
    assert_eq!(
        subcommand(&args(&["--summary=/s", "usage", "--out", "x"])),
        Some(args(&["--out", "x"]))
    );
    assert_eq!(subcommand(&args(&["usage"])), Some(Vec::new()));
    assert_eq!(subcommand(&args(&["previous", "usage"])), None);
    assert_eq!(subcommand(&[]), None);
}

#[test]
fn the_arguments_read_or_are_refused_with_why() {
    let ok = parse(&args(&[
        "--workdir",
        "w",
        "--out",
        "o",
        "--previous",
        "p",
        "--previous-missing",
        "why",
        "--spent-before",
        "1.25",
        "--credential",
        "c",
    ]))
    .unwrap();
    assert_eq!(
        ok,
        Asked {
            workdir: "w".into(),
            out: "o".into(),
            previous: Some("p".into()),
            previous_missing: Some("why".into()),
            spent_before: 1.25,
            credential: Some("c".into())
        }
    );
    for (list, want) in [
        (&["--workdir", "w"][..], "needs --workdir and --out"),
        (&["--workdir"][..], "--workdir needs a value"),
        (&["--bogus", "1"][..], "unknown argument"),
        (&["--spent-before", "-1"][..], "is no amount"),
        (&["--spent-before", "x"][..], "is no amount"),
        (&["--spent-before", "inf"][..], "is no amount"),
    ] {
        let err = parse(&args(list)).unwrap_err();
        assert!(err.contains(want), "{list:?}: {err}");
    }
}

fn run_with(list: &[&str]) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args(list), &mut out, &mut err);

    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn the_command_writes_the_data_and_the_page_and_says_the_cost() {
    let dir = TempDir::new().unwrap();
    review(dir.path());
    let work = dir.path().to_str().unwrap();
    let out = dir.path().join("review/usage");

    let (code, said, err) = run_with(&["--workdir", work, "--out", out.to_str().unwrap()]);

    assert_eq!(
        (code, said.as_str(), err.as_str()),
        (EXIT_OK, "usage_cost=1.3500\nusage_notes=0\n", "")
    );
    let data: Report = serde_json::from_str(&fs::read_to_string(out.join(DATA)).unwrap()).unwrap();
    assert_eq!(data.runs.len(), 4);
    assert!(
        fs::read_to_string(out.join(PAGE))
            .unwrap()
            .starts_with("<!DOCTYPE html>")
    );
}

#[test]
fn a_previous_report_is_compared_and_one_that_does_not_read_is_a_note_not_a_failure() {
    let dir = TempDir::new().unwrap();
    review(dir.path());
    let work = dir.path().to_str().unwrap();
    let out = dir.path().join("o");
    let out = out.to_str().unwrap();
    let before = dir.path().join("before.json");
    put(
        dir.path(),
        "before.json",
        &serde_json::to_string(&collect(dir.path(), 0.0)).unwrap(),
    );

    let (code, _, _) = run_with(&[
        "--workdir",
        work,
        "--out",
        out,
        "--previous",
        before.to_str().unwrap(),
    ]);
    assert_eq!(code, EXIT_OK);
    let page = fs::read_to_string(format!("{out}/{PAGE}")).unwrap();
    assert!(page.contains("Against the previous review"));

    put(dir.path(), "bad.json", "{");
    for previous in [dir.path().join("bad.json"), dir.path().join("none.json")] {
        let (code, said, err) = run_with(&[
            "--workdir",
            work,
            "--out",
            out,
            "--previous",
            previous.to_str().unwrap(),
        ]);
        assert_eq!(code, EXIT_OK);
        assert!(said.ends_with("usage_notes=1\n"), "{said}");
        assert!(err.contains("no comparison"), "{err}");
    }
    let page = fs::read_to_string(format!("{out}/{PAGE}")).unwrap();
    assert!(!page.contains("Against the previous review"));
    assert!(page.contains("no comparison"));
}

#[test]
fn a_previous_report_past_the_cap_is_refused() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("big.json");
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_PREVIOUS_BYTES + 1).unwrap();

    let err = read_previous(path.to_str().unwrap()).unwrap_err();

    assert!(err.contains("past the"), "{err}");
}

#[test]
fn a_wrong_command_line_or_an_output_that_cannot_be_written_fails_with_why() {
    let (code, _, err) = run_with(&["--workdir", "w"]);
    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("usage: review-run usage"), "{err}");

    let dir = TempDir::new().unwrap();
    review(dir.path());
    put(dir.path(), "blocked", "a file, not a directory");
    let out = dir.path().join("blocked");
    let (code, _, err) = run_with(&[
        "--workdir",
        dir.path().to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("create"), "{err}");

    // The data file's place is taken by a directory.
    fs::create_dir_all(dir.path().join("o/usage.json")).unwrap();
    let (code, _, err) = run_with(&[
        "--workdir",
        dir.path().to_str().unwrap(),
        "--out",
        dir.path().join("o").to_str().unwrap(),
    ]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("write"), "{err}");
}

#[test]
fn a_listing_entry_that_fails_or_is_not_text_is_a_note_never_left_out_unsaid() {
    use std::os::unix::ffi::OsStringExt;
    let entries = vec![
        Ok(OsString::from("a.md")),
        Ok(OsString::from_vec(vec![0x66, 0xff])),
        Err(io::Error::other("gone")),
        Ok(OsString::from("b.md")),
    ];
    let mut notes = Vec::new();

    let got = names(entries.into_iter(), "review/context", &mut notes);

    assert_eq!(got, ["a.md", "b.md"]);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].starts_with("review/context holds a name that is not text"));
    assert_eq!(notes[1], "list review/context: an entry did not list: gone");
}

#[test]
fn a_previous_report_that_could_not_be_fetched_is_a_counted_note_on_the_page() {
    let dir = TempDir::new().unwrap();
    review(dir.path());
    let work = dir.path().to_str().unwrap();
    let out = dir.path().join("o");
    let out = out.to_str().unwrap();

    let (code, said, err) = run_with(&[
        "--workdir",
        work,
        "--out",
        out,
        "--previous-missing",
        "api.github.com did not answer",
    ]);

    assert_eq!(code, EXIT_OK);
    assert!(said.ends_with("usage_notes=1\n"), "{said}");
    let want = "previous report not fetched: api.github.com did not answer";
    assert!(err.contains(want), "{err}");
    let page = fs::read_to_string(format!("{out}/{PAGE}")).unwrap();
    assert!(page.contains(want));
    assert!(!page.contains("Against the previous review"));
}

/// A staged credential under `dir`: its directory and the token.
fn credential(dir: &Path, token: &str) -> String {
    put(
        dir,
        "cred/.credentials.json",
        &format!("{{\"claudeAiOauth\":{{\"accessToken\":\"{token}\"}}}}"),
    );
    dir.join("cred").to_str().unwrap().to_owned()
}

const TOKEN: &str = "sk-ant-oat01-abcdefghijklmnopqrstuvwxyz0123456789";

#[test]
fn a_note_the_token_reached_is_redacted_on_stderr_and_in_both_files_and_the_run_ends_in_a_leak() {
    let dir = TempDir::new().unwrap();
    review(dir.path());
    let cred = credential(dir.path(), TOKEN);
    let work = dir.path().to_str().unwrap();
    let out = dir.path().join("o");
    let out = out.to_str().unwrap();
    // An agent's path with the token in it: a log that reads it.
    put(
        dir.path(),
        "review/logs/lang-evil.jsonl",
        &format!(
            "{{\"type\":\"assistant\",\"message\":{{\"id\":\"m\",\"model\":\"m\",\"usage\":{{\"output_tokens\":1}},\"content\":[{{\"type\":\"tool_use\",\"id\":\"r\",\"name\":\"Read\",\"input\":{{\"file_path\":\"review/bundle.md/{TOKEN}\"}}}}]}}}}\n"
        ),
    );

    let (code, said, err) = run_with(&[
        "--workdir",
        work,
        "--out",
        out,
        "--credential",
        &cred,
        "--previous-missing",
        TOKEN,
    ]);

    assert_eq!(code, EXIT_LEAK);
    for text in [
        &said,
        &err,
        &fs::read_to_string(format!("{out}/{DATA}")).unwrap(),
        &fs::read_to_string(format!("{out}/{PAGE}")).unwrap(),
    ] {
        assert!(!text.contains(TOKEN), "{text}");
    }
    assert!(err.contains("revoke and rotate it"), "{err}");
    assert!(err.contains("size of"), "{err}");
}

#[test]
fn a_report_the_token_never_reached_ends_in_0_given_the_credential() {
    let dir = TempDir::new().unwrap();
    review(dir.path());
    let cred = credential(dir.path(), TOKEN);

    let (code, _, err) = run_with(&[
        "--workdir",
        dir.path().to_str().unwrap(),
        "--out",
        dir.path().join("o").to_str().unwrap(),
        "--credential",
        &cred,
    ]);

    assert_eq!(code, EXIT_OK, "{err}");
}

#[test]
fn a_credential_that_does_not_read_or_is_too_short_fails_closed_naming_no_token() {
    let dir = TempDir::new().unwrap();
    review(dir.path());
    let work = dir.path().to_str().unwrap();
    let out = dir.path().join("o");
    let out = out.to_str().unwrap();
    let short = credential(dir.path(), "tiny");
    for cred in [dir.path().join("none").to_str().unwrap().to_owned(), short] {
        let (code, said, err) = run_with(&["--workdir", work, "--out", out, "--credential", &cred]);
        assert_eq!(code, EXIT_FAILURE, "{err}");
        assert!(said.is_empty());
        assert!(!err.contains("tiny"), "{err}");
    }
    assert!(!dir.path().join("o").exists());
}

#[test]
fn a_text_an_agent_chose_is_quoted_escaped_and_cut() {
    assert_eq!(quoted("a\nb\"c"), "\"a\\nb\\\"c\"");
    let long = "y".repeat(NOTE_TEXT_CHARS + 5);
    let got = quoted(&long);
    assert_eq!(got, format!("\"{}...\"", "y".repeat(NOTE_TEXT_CHARS)));
    let exact = "y".repeat(NOTE_TEXT_CHARS);
    assert_eq!(quoted(&exact), format!("\"{exact}\""));
}

#[test]
fn runs_and_models_of_equal_cost_come_in_name_order() {
    let dir = TempDir::new().unwrap();
    for agent in ["lang-b", "lang-a"] {
        put(
            dir.path(),
            &format!("review/logs/{agent}.jsonl"),
            &result("claude-haiku-5-5", 0.5, 1, 1),
        );
    }
    for (agent, model) in [("lang-c", "claude-zed-5-5"), ("lang-d", "claude-alpha-5-5")] {
        put(
            dir.path(),
            &format!("review/logs/{agent}.jsonl"),
            &result(model, 0.25, 1, 1),
        );
    }

    let r = collect(dir.path(), 0.0);

    let agents: Vec<_> = r.runs.iter().map(|x| x.agent.as_str()).collect();
    assert_eq!(agents[..2], ["lang-a", "lang-b"]);
    let models: Vec<_> = r.models.iter().map(|m| m.model.as_str()).collect();
    assert_eq!(
        models,
        ["claude-haiku-5-5", "claude-alpha-5-5", "claude-zed-5-5"]
    );
}

#[test]
fn a_previous_report_that_stats_but_does_not_read_is_refused_with_why() {
    let dir = TempDir::new().unwrap();
    // A file with no read permission; a directory would fail the same way.
    let path = dir.path().join("p.json");
    fs::create_dir(&path).unwrap();

    let e = read_previous(path.to_str().unwrap()).unwrap_err();

    assert!(e.starts_with("read "), "{e}");
}

#[test]
fn a_credential_with_no_token_or_a_work_directory_that_does_not_read_fails_closed() {
    let dir = TempDir::new().unwrap();
    let cred = credential(dir.path(), TOKEN);
    let out = dir.path().join("o");
    let out = out.to_str().unwrap();
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let missing = dir.path().join("gone");

    for (work, cred) in [
        (dir.path(), empty.to_str().unwrap()),
        (missing.as_path(), cred.as_str()),
    ] {
        let (code, said, _) = run_with(&[
            "--workdir",
            work.to_str().unwrap(),
            "--out",
            out,
            "--credential",
            cred,
        ]);
        assert_eq!((code, said.as_str()), (EXIT_FAILURE, ""));
    }
}
