use std::fs;
use std::path::PathBuf;

use testkit::TempDir;

use super::*;
use crate::host::Output;
use crate::host::fake::FakeHost;
use crate::world::{INSTRUCTION_NAMES, INSTRUCTIONS_TEXT};

fn component(kind: Kind, name: &str) -> Component {
    Component {
        name: name.to_owned(),
        kind,
        file: String::new(),
        text: String::new(),
        model: "haiku".to_owned(),
        effort: "low".to_owned(),
        max_turns: 20,
        tools: Vec::new(),
        strict_lines: true,
        skills: Vec::new(),
    }
}

fn world(class: &str) -> World {
    World {
        main: PathBuf::from("/work/main"),
        class: class.to_owned(),
        touched: 1,
        seeded: vec!["review/reports/lang-rust.md".to_owned()],
        notes: Vec::new(),
    }
}

#[test]
fn a_specialist_run_over_a_part_is_told_to_read_that_part_alone() {
    let w = world("standard");
    let c = component(Kind::Specialist, "lang-rust");

    let part = prompt_over(&c, &w, Some("review/diffs/lang-rust.2.diff"));

    assert!(
        part.contains("Read only your own diff, `review/diffs/lang-rust.2.diff`, alone first;"),
        "{part}"
    );
    assert!(!part.contains("`review/diffs/lang-rust.diff`"), "{part}");
    assert_eq!(prompt(&c, &w), prompt_over(&c, &w, None));
    let general = component(Kind::Generalist, "review-code");
    assert_eq!(
        prompt_over(&general, &w, Some("x.diff")),
        prompt(&general, &w)
    );
}

#[test]
fn a_command_over_a_part_carries_the_part_s_prompt() {
    let w = world("standard");
    let c = component(Kind::Specialist, "lang-rust");
    let log = Path::new("log.jsonl");
    let deadline = Duration::from_secs(1);

    let over = command_over(
        &c,
        &w,
        None,
        log,
        deadline,
        Some("review/diffs/lang-rust.1.diff"),
    );

    assert_eq!(
        over.args[1],
        prompt_over(&c, &w, Some("review/diffs/lang-rust.1.diff"))
    );
    assert_eq!(
        command_over(&c, &w, None, log, deadline, None),
        super::command(&c, &w, None, log, deadline)
    );
}

#[test]
fn each_kind_gets_its_prompt() {
    let w = world("standard");

    let specialist = prompt(&component(Kind::Specialist, "lang-rust"), &w);
    assert!(
        specialist.contains("You are `lang-rust`, a specialist"),
        "{specialist}"
    );
    assert!(
        specialist.contains("`review/diffs/lang-rust.diff`"),
        "{specialist}"
    );
    assert!(
        specialist.contains("You write no file: state each finding as one line in your text"),
        "{specialist}"
    );
    assert!(
        specialist.ends_with(
            "and answer with your outcome line alone, `outcome: findings — <sentence>` \
             or `outcome: none — <sentence>`. The review assembles your report from \
             the lines you stated."
        ),
        "{specialist}"
    );
    assert!(!specialist.contains("review/reports"), "{specialist}");
    // The bundle is too large for one read on a large change, so a
    // specialist reads its own diff and its own small context alone.
    assert!(
        specialist.contains(
            "Read only your own diff, `review/diffs/lang-rust.diff`, alone first; \
             then `review/context/lang-rust.md`, which names the review class, your \
             dispatch row and the deterministic findings on your files; never \
             `review/bundle.md`."
        ),
        "{specialist}"
    );
    assert!(
        !specialist.contains("Read `review/bundle.md`"),
        "{specialist}"
    );

    let generalist = prompt(&component(Kind::Generalist, "review-code"), &w);
    assert!(
        generalist.contains("You are `review-code`, a generalist"),
        "{generalist}"
    );
    assert!(
        generalist.contains("The review class is standard and the change touches 1 ids."),
        "{generalist}"
    );
    assert!(
        generalist.contains(
            "Your weighing pack, `review/packs/review-code.md`, holds the class and the touched \
             ids, your specialists' reports, `review/reports/lang-rust.md`, whole, the hunk at \
             each place they name, where to read each requirement they cite, and the diff of \
             your specialists' files: read it whole."
        ),
        "{generalist}"
    );
    assert!(
        generalist.contains(
            "Open files of `pr-head/` or `review/pr.diff` only to confirm a place the pack \
             does not show."
        ),
        "{generalist}"
    );
    assert!(!generalist.contains("review/bundle.md"), "{generalist}");

    let mut bare = world("light");
    bare.touched = 0;
    bare.seeded.clear();
    let generalist = prompt(&component(Kind::Generalist, "review-code"), &bare);
    assert!(
        generalist.contains("the change touches 0 ids."),
        "{generalist}"
    );
    assert!(generalist.contains("reports, none, whole"), "{generalist}");
}

#[test]
fn every_kind_is_told_to_read_the_pull_request_s_tree_and_not_main_s() {
    let w = world("standard");

    for (kind, name) in [
        (Kind::Specialist, "srs-security"),
        (Kind::Generalist, "review-spec"),
        (Kind::Consultant, "persona-agent"),
    ] {
        let prompt = prompt(&component(kind, name), &w);

        // A path a diff or an agent's instructions name is relative to the
        // repository, and the work directory's root is main's tree: an
        // agent that reads it there judges the change against main.
        assert!(prompt.contains(HEAD_TREE), "{prompt}");
        assert!(!prompt.contains("  "), "{prompt}");
        // Where the pull request's instruction files are is said once,
        // beside the tree they are missing from.
        assert_eq!(prompt.matches(INSTRUCTIONS_TEXT).count(), 1, "{prompt}");
    }
    // Every file the workflow moves out of `pr-head/` is named: an agent
    // that looks for one there finds nothing and searches around the
    // work directory, where the run refuses it.
    for name in INSTRUCTION_NAMES {
        assert!(HEAD_TREE.contains(&format!("`{name}")), "{name}");
    }
    // The whole wording is pinned: the middle clause is what stops an
    // agent from opening a path as its diff or its instructions give it.
    assert_eq!(
        HEAD_TREE,
        "The pull request's tree is in `pr-head/`: read and search the repository's files \
         there, each as `pr-head/<its path>`, whatever path your diff or your instructions \
         name. The tree around it is main's: it shows only what the change replaced, and \
         nothing the pull request adds. `pr-head/` holds no agent instructions: the pull \
         request's `.claude/` directories and its `CLAUDE.md`, `CLAUDE.local.md`, \
         `AGENTS.md` and `.mcp.json` files are text in `review/pr-instructions.txt`, each \
         file under a `===== <its path> =====` line."
    );
}

fn args_of(c: &Command) -> Vec<&str> {
    c.args.iter().map(String::as_str).collect()
}

fn has(args: &[&str], pair: [&str; 2]) -> bool {
    args.windows(2).any(|w| w == pair)
}

#[test]
fn a_specialist_runs_as_the_session_s_agent_with_the_review_s_tools() {
    let w = world("standard");
    let log = PathBuf::from("/logs/run.jsonl");

    let c = command(
        &component(Kind::Specialist, "lang-rust"),
        &w,
        None,
        &log,
        Duration::from_secs(9),
    );

    assert_eq!(c.program, "claude");
    assert_eq!(c.cwd, PathBuf::from("/work/main"));
    assert_eq!(c.stdout_to, Some(log));
    assert_eq!(c.deadline, Some(Duration::from_secs(9)));
    let args = args_of(&c);
    assert_eq!(args[0], "-p");
    assert!(args[1].starts_with("You are `lang-rust`"));
    assert!(has(&args, ["--max-turns", "20"]));
    assert!(has(&args, ["--allowedTools", TOOLS]));
    assert!(has(&args, ["--disallowedTools", DISALLOWED]));
    assert!(has(&args, ["--agent", "lang-rust"]));
    assert!(!args.contains(&"--model"));
    assert!(!args.contains(&"--effort"));
}

#[test]
fn every_run_logs_stream_json_without_a_session_from_the_project_s_settings() {
    let w = world("standard");
    let log = PathBuf::from("/logs/run.jsonl");

    let c = command(
        &component(Kind::Specialist, "lang-rust"),
        &w,
        None,
        &log,
        Duration::from_secs(9),
    );

    let args = args_of(&c);
    assert!(has(&args, ["--output-format", "stream-json"]));
    assert!(args.contains(&"--verbose"));
    assert!(args.contains(&"--no-session-persistence"));
    assert!(has(&args, ["--setting-sources", "project"]));
    assert!(has(&args, ["--add-dir", "pr-head"]));
}

#[test]
fn a_model_override_and_a_generalist_s_tools_are_passed() {
    let w = world("standard");
    let log = PathBuf::from("/logs/run.jsonl");
    let mut generalist = component(Kind::Generalist, "review-code");
    generalist.max_turns = 40;

    let c = command(
        &generalist,
        &w,
        Some("claude-opus-5-5"),
        &log,
        Duration::from_secs(9),
    );

    let args = args_of(&c);
    assert!(has(&args, ["--agent", "review-code"]));
    assert!(has(&args, ["--model", "claude-opus-5-5"]));
    assert!(has(&args, ["--max-turns", "40"]));
    assert!(has(&args, ["--allowedTools", TOOLS]));
    assert!(has(&args, ["--disallowedTools", DISALLOWED]));
}

#[test]
fn run_reads_the_log_the_command_wrote() {
    let dir = TempDir::new().unwrap();
    let log = dir.path().join("run.jsonl");
    let mut host = FakeHost::new(dir.path());
    host.claude = Box::new(|c: &Command| {
        fs::write(
            c.stdout_to.as_ref().unwrap(),
            "{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"outcome: sound\",\"num_turns\":2}\n",
        )
        .unwrap();
        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    });
    let c = Command::new("claude", &["-p", "x"], dir.path()).logging_to(&log);

    let got = run(&host, &c).unwrap();

    assert!(got.answered);
    assert_eq!(got.answer, "outcome: sound");
    assert_eq!(got.turns, 2);
}

#[test]
fn run_marks_a_run_the_deadline_killed() {
    let dir = TempDir::new().unwrap();
    let log = dir.path().join("run.jsonl");
    let mut host = FakeHost::new(dir.path());
    host.claude = Box::new(|c: &Command| {
        fs::write(c.stdout_to.as_ref().unwrap(), "{\"type\":\"system\"}\n").unwrap();
        Ok(Output {
            code: None,
            timed_out: true,
            ..Output::default()
        })
    });
    let c = Command::new("claude", &[], dir.path()).logging_to(&log);

    let got = run(&host, &c).unwrap();

    assert!(!got.answered);
    assert_eq!(got.subtype, "deadline");
}

#[test]
fn run_names_what_it_cannot_do() {
    let dir = TempDir::new().unwrap();
    let mut host = FakeHost::new(dir.path());
    host.claude = Box::new(|_| {
        Ok(Output {
            code: Some(0),
            ..Output::default()
        })
    });

    let err = run(&host, &Command::new("claude", &[], dir.path())).unwrap_err();
    assert_eq!(err, "the run logs to no file");

    let log = dir.path().join("none.jsonl");
    let err = run(
        &host,
        &Command::new("claude", &[], dir.path()).logging_to(&log),
    )
    .unwrap_err();
    assert!(
        err.starts_with(&format!("read {}: ", log.display())),
        "{err}"
    );

    let err = run(
        &host,
        &Command::new("other", &[], dir.path()).logging_to(&log),
    )
    .unwrap_err();
    assert_eq!(err, "other: not found");
}

#[test]
fn every_agent_is_told_where_a_place_s_line_number_comes_from() {
    let w = world("standard");

    for (kind, name) in [
        (Kind::Specialist, "lang-rust"),
        (Kind::Generalist, "review-code"),
        (Kind::Consultant, "persona-agent"),
    ] {
        let prompt = prompt(&component(kind, name), &w);

        // The whole diff an agent is named is the bundle's, whose lines
        // carry their numbers, never the one git wrote beside it: a
        // reader's tool numbers that file's own lines.
        assert!(prompt.contains(LINE_NUMBERS), "{prompt}");
        assert!(prompt.contains("`review/pr.diff`"), "{prompt}");
        assert!(!prompt.contains(" `pr.diff`"), "{prompt}");
    }
    assert_eq!(
        LINE_NUMBERS,
        "Each line of a diff under `review/` starts with its line number in the pull \
         request's file: a finding's place takes that number, never the number of the \
         line in the diff."
    );
}

#[test]
fn a_consultant_gets_the_target_a_skill_hands_it() {
    let w = world("standard");

    let consultant = prompt(&component(Kind::Consultant, "persona-agent"), &w);

    assert!(
        consultant.starts_with("You are `persona-agent`. Review this pull request"),
        "{consultant}"
    );
    assert!(consultant.contains("`pr-head/`"), "{consultant}");
    assert!(consultant.contains("`review/pr.diff`"), "{consultant}");
    assert!(consultant.contains("`review/bundle.md`"), "{consultant}");
    assert!(consultant.contains("write none"), "{consultant}");
    assert!(!consultant.contains("review/reports"), "{consultant}");
    assert!(!consultant.contains("  "), "{consultant}");
}

#[test]
fn a_consultant_runs_as_the_session_s_agent_on_the_model_it_resolved() {
    let w = world("standard");
    let log = PathBuf::from("/logs/run.jsonl");
    let mut consultant = component(Kind::Consultant, "persona-agent");
    consultant.model = "claude-sonnet-5-5".to_owned();
    consultant.max_turns = 40;

    let c = command(&consultant, &w, None, &log, Duration::from_secs(9));
    let args = args_of(&c);
    assert!(has(&args, ["--agent", "persona-agent"]));
    assert!(has(&args, ["--model", "claude-sonnet-5-5"]));
    assert!(has(&args, ["--max-turns", "40"]));
    assert!(has(&args, ["--allowedTools", TOOLS]));
    assert!(has(&args, ["--disallowedTools", DISALLOWED]));
    assert!(!args.contains(&"--effort"));

    let c = command(
        &consultant,
        &w,
        Some("claude-opus-5-5"),
        &log,
        Duration::from_secs(9),
    );
    assert!(has(&args_of(&c), ["--model", "claude-opus-5-5"]));
}

#[test]
fn every_agent_reads_alone_and_is_refused_every_writing_tool() {
    // Pinned as text, so a writing tool re-added to either list fails
    // here rather than passing every test that compares the constants.
    assert_eq!(TOOLS, "Read,Glob,Grep");
    assert_eq!(
        DISALLOWED,
        "Bash,Edit,Write,NotebookEdit,WebFetch,WebSearch,Agent,\
         Read(//proc/**),Read(//sys/**),Read(//dev/**)"
    );
}

#[test]
fn every_run_is_capped_at_its_tier_s_budget() {
    // Pinned as text, so a cap raised or dropped fails here rather than
    // passing every test that compares the constants.
    assert_eq!(budget_usd(Kind::Specialist), "0.30");
    assert_eq!(budget_usd(Kind::Generalist), "1.50");
    let w = world("standard");
    let log = PathBuf::from("/logs/run.jsonl");
    for (kind, name, want) in [
        (Kind::Specialist, "lang-rust", "0.30"),
        (Kind::Generalist, "review-code", "1.50"),
        (Kind::Consultant, "persona-agent", "1.50"),
    ] {
        let c = command(
            &component(kind, name),
            &w,
            None,
            &log,
            Duration::from_secs(9),
        );

        assert!(has(&args_of(&c), ["--max-budget-usd", want]), "{name}");
        assert_eq!(budget_usd(kind), want, "{name}");
    }
}

#[test]
fn a_generalist_s_reserve_is_half_its_cap_and_a_specialist_s_its_whole_cap() {
    // Pinned as text, as the caps are.
    assert_eq!(usd(reserve_of(Kind::Specialist)), "0.30");
    assert_eq!(usd(reserve_of(Kind::Generalist)), "0.75");
    assert_eq!(usd(reserve_of(Kind::Consultant)), "0.75");
}

#[test]
fn a_command_is_capped_at_what_the_review_holds_for_it() {
    let w = world("standard");
    let log = PathBuf::from("/logs/run.jsonl");
    let mut c = command(
        &component(Kind::Generalist, "review-code"),
        &w,
        None,
        &log,
        Duration::from_secs(9),
    );

    cap(&mut c, 0.904);

    assert!(has(&args_of(&c), ["--max-budget-usd", "0.90"]));
    assert!(!args_of(&c).contains(&"1.50"));
    // A command that passes no cap is left as it is.
    let mut bare = Command::new("claude", &["-p", "x"], Path::new("/w"));
    let before = bare.args.clone();
    cap(&mut bare, 0.9);
    assert_eq!(bare.args, before);
}

#[test]
fn a_command_asks_another_prompt_in_place_of_its_own() {
    let mut c = Command::new("claude", &["--verbose", "-p", "x", "y"], Path::new("/w"));

    ask(&mut c, "again".to_owned());

    assert_eq!(c.args, ["--verbose", "-p", "again", "y"]);
    // A command that asks nothing is left as it is.
    let mut bare = Command::new("claude", &["--version"], Path::new("/w"));
    ask(&mut bare, "again".to_owned());
    assert_eq!(bare.args, ["--version"]);
}

#[test]
fn every_agent_is_refused_reads_outside_its_trees_and_of_the_process_files() {
    // Pinned as text: the process files hold every environment on the
    // machine, the review's own among them, and nothing outside the two
    // trees is the agent's to read (ENG-28).
    assert_eq!(
        SETTINGS,
        r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true},"claudeMdExcludes":["**/CLAUDE.md"]}"#
    );
    for root in ["//proc/**", "//sys/**", "//dev/**"] {
        assert!(DISALLOWED.contains(&format!("Read({root})")), "{root}");
    }
    let c = command(
        &component(Kind::Specialist, "lang-rust"),
        &world("standard"),
        None,
        &PathBuf::from("/l"),
        Duration::from_secs(1),
    );
    assert!(has(&args_of(&c), ["--settings", SETTINGS]));
}

#[test]
fn every_run_writes_the_one_hour_prompt_cache() {
    // Pinned as text: the variable outranks every setting of the command
    // line, so a run writes the hour's cache on any account.
    assert_eq!(CACHE_TTL, ("CLAUDE_CODE_PROMPT_CACHE_TTL", "1h"));
    for kind in [Kind::Specialist, Kind::Generalist, Kind::Consultant] {
        let c = command(
            &component(kind, "lang-rust"),
            &world("standard"),
            None,
            &PathBuf::from("/l"),
            Duration::from_secs(1),
        );
        let ttl = (CACHE_TTL.0.to_owned(), CACHE_TTL.1.to_owned());
        assert_eq!(c.env, vec![ttl], "{kind:?}");
    }
}

#[test]
fn every_agent_loads_no_skills_and_no_developer_memory() {
    // A reviewer never uses the developer workflow of CLAUDE.md nor a
    // skill: each costs tokens on every turn of every run.
    for kind in [Kind::Specialist, Kind::Generalist, Kind::Consultant] {
        let c = command(
            &component(kind, "lang-rust"),
            &world("standard"),
            None,
            &PathBuf::from("/l"),
            Duration::from_secs(1),
        );
        let args = args_of(&c);
        assert!(args.contains(&"--disable-slash-commands"), "{kind:?}");
        assert!(SETTINGS.contains(r#""claudeMdExcludes":["**/CLAUDE.md"]"#));
    }
}

#[test]
fn a_command_hands_the_run_the_text_of_the_skills_the_component_names() {
    let w = world("standard");
    let mut c = component(Kind::Specialist, "lang-rust");
    let appended = |c: &Component| {
        let cmd = command(c, &w, None, Path::new("log.jsonl"), Duration::from_secs(1));
        let at = cmd.args.iter().position(|a| a == "--append-system-prompt");
        at.map(|i| cmd.args[i + 1].clone())
    };
    assert_eq!(appended(&c), None);
    c.skills = vec![crate::skill::Skill {
        name: "checks".to_owned(),
        text: "Check it.\n".to_owned(),
    }];

    assert_eq!(appended(&c), crate::skill::prompt(&c.skills));
}
