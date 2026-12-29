use super::*;

fn bench(name: &'static str) -> Benchmark {
    Benchmark {
        name,
        requirement: "NFR-01",
        coverage: Coverage::Target,
        measures: "something",
        args: &[],
        fixture: Fixture::None,
    }
}

#[test]
fn the_suite_has_no_problems() {
    assert!(problems(&SUITE, &RETIRED).is_empty());
}

#[test]
fn problems_names_a_name_the_samples_file_cannot_carry() {
    assert_eq!(
        problems(&[bench("core start")], &[]),
        [r#"benchmark "core start" is not lowercase letters, digits and underscores"#]
    );
}

#[test]
fn problems_names_a_benchmark_registered_twice() {
    assert_eq!(
        problems(&[bench("a"), bench("b"), bench("a")], &[]),
        ["benchmark a is registered twice"]
    );
}

#[test]
fn problems_names_a_benchmark_registered_and_retired() {
    assert_eq!(
        problems(&[bench("a")], &["a"]),
        ["benchmark a is registered and retired"]
    );
}

#[test]
fn ingestion_is_timed_over_a_transcript_in_a_fresh_home() {
    let ingest = SUITE.iter().find(|b| b.requirement == "NFR-04").unwrap();

    assert_eq!(ingest.coverage, Coverage::Target);
    assert_eq!(ingest.args, ["ingest", "--all"]);
    assert_eq!(
        ingest.fixture,
        Fixture::Transcript {
            lines: INGEST_LINES
        }
    );
}

#[test]
fn the_store_taking_fifty_runs_is_a_floor_of_nfr_05() {
    let scale = SUITE.iter().find(|b| b.requirement == "NFR-05").unwrap();

    assert_eq!(scale.coverage, Coverage::Floor);
    assert_eq!(scale.args, ["ingest", "--all"]);
    assert_eq!(
        scale.fixture,
        Fixture::Runs {
            runs: SCALE_RUNS,
            lines: SCALE_LINES
        }
    );
    assert_eq!(SCALE_RUNS, 50, "as many runs as NFR-05 has write at once");
}

#[test]
fn the_core_start_up_is_a_floor_not_a_hook_handler() {
    let start_up = SUITE.iter().find(|b| b.name == "core_start_up").unwrap();

    assert_eq!(start_up.coverage, Coverage::Floor);
    assert_eq!(start_up.args, ["version"]);
}

#[test]
fn every_nfr_id_eng_15_names_but_nfr_02_nfr_03_and_nfr_04_is_awaiting_a_benchmark_of_real_code() {
    let ids: Vec<&str> = AWAITING.iter().map(|a| a.requirement).collect();

    assert_eq!(ids, ["NFR-01", "NFR-05"]);
    assert!(AWAITING.iter().all(|a| !a.on.is_empty()));
}

#[test]
fn each_hook_handler_is_timed_on_its_hook_input_in_a_fresh_home() {
    let start = SUITE
        .iter()
        .find(|b| b.name == "hook_session_start")
        .unwrap();
    let prompt = SUITE
        .iter()
        .find(|b| b.name == "hook_user_prompt_submit")
        .unwrap();

    assert_eq!(
        (start.requirement, start.coverage, start.args),
        ("NFR-02", Coverage::Target, &["hook", "SessionStart"][..])
    );
    assert_eq!(
        start.fixture,
        Fixture::HookInput {
            hook: "SessionStart"
        }
    );
    assert_eq!(
        (prompt.requirement, prompt.coverage),
        ("NFR-01", Coverage::Floor)
    );
}

#[test]
fn the_session_start_handler_is_timed_building_a_restore_block_too() {
    let at = |name: &str| SUITE.iter().position(|b| b.name == name).unwrap();
    let block = SUITE[at("hook_session_start_restore_block")];

    assert_eq!(
        at("hook_session_start_restore_block"),
        at("hook_session_start") + 1
    );
    assert_eq!(
        (block.requirement, block.coverage, block.args),
        ("NFR-02", Coverage::Target, &["hook", "SessionStart"][..])
    );
    assert_eq!(
        block.fixture,
        Fixture::RestoreBlock {
            pins: RESTORE_PINS,
            quarantines: RESTORE_QUARANTINES,
        }
    );
    assert_eq!((RESTORE_PINS, RESTORE_QUARANTINES), (24, 50));
}

#[test]
fn the_session_start_handler_is_timed_over_a_run_that_joined_rooms() {
    let b = SUITE
        .iter()
        .find(|b| b.name == "hook_session_start_joined_rooms")
        .unwrap();

    assert_eq!(
        (b.requirement, b.coverage, b.args),
        ("NFR-02", Coverage::Target, &["hook", "SessionStart"][..])
    );
    let (rooms, pins) = (JOINED_ROOMS, RESTORE_PINS);
    assert_eq!(b.fixture, Fixture::JoinedRooms { rooms, pins });
    let held = format!("joined {rooms} rooms holding {pins} pins");
    assert!(b.measures.contains(&held), "{}", b.measures);
}

#[test]
fn both_hook_handlers_are_timed_over_a_home_that_recorded_many_runs() {
    for (name, hook, requirement, coverage) in [
        (
            "hook_session_start_many_runs",
            "SessionStart",
            "NFR-02",
            Coverage::Target,
        ),
        (
            "hook_user_prompt_submit_many_runs",
            "UserPromptSubmit",
            "NFR-01",
            Coverage::Floor,
        ),
    ] {
        let b = SUITE.iter().find(|b| b.name == name).unwrap();

        assert_eq!(
            (b.requirement, b.coverage, b.args),
            (requirement, coverage, &["hook", hook][..])
        );
        assert_eq!(
            b.fixture,
            Fixture::RecordedRuns {
                hook,
                runs: RECORDED_RUNS,
                lines: RECORDED_LINES,
            }
        );
    }
}

#[test]
fn a_planned_checks_tool_call_is_timed_over_nfr_01s_generated_worktree_a_floor() {
    for (name, hook) in [
        ("hook_pre_tool_use_planned_check", "PreToolUse"),
        ("hook_post_tool_use_planned_check", "PostToolUse"),
    ] {
        let b = SUITE.iter().find(|b| b.name == name).unwrap();

        assert_eq!(
            (b.requirement, b.coverage, b.args),
            ("NFR-01", Coverage::Floor, &["hook", hook][..])
        );
        assert_eq!(
            b.fixture,
            Fixture::PlannedCheck {
                hook,
                files: PLANNED_FILES,
                bytes: PLANNED_BYTES,
            }
        );
    }
    assert_eq!(
        (PLANNED_FILES, PLANNED_BYTES),
        (3_000, 32 * 1024 * 1024),
        "NFR-01's generated worktree"
    );
}

#[test]
fn search_is_timed_over_an_ingested_store_fed_one_recall_request() {
    let search = SUITE.iter().find(|b| b.requirement == "NFR-03").unwrap();

    assert_eq!(search.coverage, Coverage::Target);
    assert_eq!(search.args, ["mcp"]);
    assert_eq!(
        search.fixture,
        Fixture::Search {
            lines: SEARCH_LINES,
            prepare: &["ingest", "--all"],
        }
    );
}
