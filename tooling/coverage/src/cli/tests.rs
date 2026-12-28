use super::*;
use crate::tests::FakeHost;
use std::cell::RefCell;

const METADATA: &str = r#"{
  "workspace_root": "/w",
  "packages": [{"name": "srs", "manifest_path": "/w/srs/Cargo.toml", "targets": []}],
  "metadata": {"coverage": {"floors": {"all": 100}, "pyramid": true}}
}"#;

fn host(report: &str) -> FakeHost {
    FakeHost {
        metadata: METADATA.into(),
        reports: RefCell::new([report.to_owned()].into()),
        sources: vec![
            ("/w/srs/src/tests.rs".into(), "#[test]\n".repeat(3)),
            ("/w/srs/tests/gates.rs".into(), "#[test]\n".repeat(2)),
        ],
        scenarios: 1,
        ..FakeHost::default()
    }
}

fn invoke(args: &[&str], host: &FakeHost, summary: Option<&Path>) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        args.iter().map(|a| (*a).to_owned()),
        &mut out,
        &mut err,
        host,
        summary,
        false,
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn run_prints_the_table_and_writes_each_layer() {
    let host = host("SF:/w/srs/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(&["--out", "cov"], &host, Some(Path::new("summary.md")));

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.contains("| srs | 1 | 100.0% |"), "{out}");
    let files = host.files.borrow();
    assert!(files.contains_key(Path::new("cov/unit.lcov")));
    assert!(
        files[Path::new("summary.md")].starts_with("## Line coverage per test layer\n\n| Crate |")
    );
}

#[test]
fn run_fails_on_a_crate_below_its_floor() {
    let host = host("SF:/w/srs/src/lib.rs\nDA:1,1\nDA:2,0\n");

    let (code, _, err) = invoke(&["--out=cov"], &host, None);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains(
            "coverage: srs is at 50.0% of its lines (1/2) in every test layer together, want 100%"
        ),
        "{err}"
    );
    assert!(host.files.borrow().contains_key(Path::new("cov/all.lcov")));
}

#[test]
fn run_fails_when_the_measurement_does() {
    for needle in ["metadata", "--lib", "append"] {
        let host = FakeHost {
            fail_on: Some(needle),
            ..host("")
        };
        let (code, _, err) = invoke(&[], &host, Some(Path::new("summary.md")));
        assert_eq!(code, EXIT_FAILURE, "{needle}");
        assert!(err.starts_with("coverage: "), "{needle}: {err}");
    }

    let host = FakeHost {
        metadata: "not json".into(),
        ..host("")
    };
    assert!(invoke(&[], &host, None).2.contains("read cargo metadata"));
}

#[test]
fn run_measures_one_layer_and_writes_only_its_lcov() {
    let host = host("SF:/w/srs/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(&["--layer", "unit", "--out", "cov"], &host, None);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(out, "wrote cov/unit.lcov\n");
    {
        let calls = host.calls.borrow();
        assert!(
            calls.contains(
                &"cargo llvm-cov --no-report --workspace --locked --lib --bins".to_owned()
            )
        );
        assert!(!calls.iter().any(|c| c.contains("--test")), "{calls:?}");
    }
    assert!(!host.files.borrow().contains_key(Path::new("cov/all.lcov")));

    let (code, out, _) = invoke(&["--layer=integration"], &host, None);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out, "no integration tests to measure\n");
}

/// A host whose workspace has a `bdd` target, as the real one does.
fn host_with_bdd(report: &str) -> FakeHost {
    FakeHost {
        metadata: METADATA.replace(
            r#""targets": []"#,
            r#""targets": [{"name": "bdd", "kind": ["test"]}]"#,
        ),
        ..host(report)
    }
}

#[test]
fn run_measures_one_shard_of_the_end_to_end_layer() {
    let host = host_with_bdd("SF:/w/srs/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(
        &["--out", "cov", "--layer=e2e", "--shard", "2/4"],
        &host,
        None,
    );

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(out, "wrote cov/e2e-2-of-4.lcov\n");
    assert!(host.calls.borrow().contains(
        &"cargo llvm-cov --no-report --workspace --locked --test bdd -- --shard 2/4".to_owned()
    ));
    assert!(
        host.files
            .borrow()
            .contains_key(Path::new("cov/e2e-2-of-4.lcov"))
    );

    let (code, out, _) = invoke(&["--shard=1/2", "--layer", "e2e"], &host, None);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out, "wrote target/coverage/e2e-1-of-2.lcov\n");
}

#[test]
fn run_measures_one_shard_of_the_unit_layer() {
    let host = host("SF:/w/srs/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(
        &["--out", "cov", "--layer", "unit", "--shard", "1/1"],
        &host,
        None,
    );

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(out, "wrote cov/unit-1-of-1.lcov\n");
    assert!(
        host.calls
            .borrow()
            .contains(&"cargo llvm-cov --no-report --locked -p srs --lib --bins".to_owned())
    );
}

#[test]
fn run_refuses_a_prebuilt_unit_shard() {
    let host = host("");

    let (code, _, err) = invoke(
        &["--layer", "unit", "--shard", "1/2", "--prebuilt"],
        &host,
        None,
    );

    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("--prebuilt goes with --layer e2e"), "{err}");
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn run_merges_the_shards_of_the_end_to_end_layer() {
    let host = host("");
    for index in 1..=2 {
        host.files.borrow_mut().insert(
            format!("cov/e2e-{index}-of-2.lcov").into(),
            format!("SF:/w/srs/src/lib.rs\nDA:{index},1\n"),
        );
    }
    host.files.borrow_mut().insert(
        "cov/e2e-others.lcov".into(),
        "SF:/w/srs/src/lib.rs\nDA:1,1\n".into(),
    );

    let (code, out, err) = invoke(&["--merge", "--out", "cov"], &host, None);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.contains("| srs | 2 | 0.0% | 0.0% | 100.0% | 100.0% |"),
        "{out}"
    );
    assert!(
        out.contains("end-to-end 1 (1 scenarios)"),
        "scenarios are counted once, not per shard: {out}"
    );
    assert!(host.files.borrow().contains_key(Path::new("cov/e2e.lcov")));

    host.files
        .borrow_mut()
        .remove(Path::new("cov/e2e-2-of-2.lcov"));
    let (code, _, err) = invoke(&["--merge", "--out", "cov"], &host, None);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("lack shard 2 of 2"), "{err}");

    host.files
        .borrow_mut()
        .remove(Path::new("cov/e2e-others.lcov"));
    host.files.borrow_mut().insert(
        "cov/e2e-2-of-2.lcov".into(),
        "SF:/w/srs/src/lib.rs\nDA:2,1\n".into(),
    );
    let (code, _, err) = invoke(&["--merge", "--out", "cov"], &host, None);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("lack e2e-others.lcov"), "{err}");
}

#[test]
fn run_measures_the_end_to_end_targets_beside_the_scenario_runner() {
    let host = FakeHost {
        metadata: METADATA.replace(
            r#""targets": []"#,
            r#""targets": [{"name": "bdd", "kind": ["test"]}, {"name": "e2e_x", "kind": ["test"]}]"#,
        ),
        ..host("SF:/w/srs/src/lib.rs\nDA:1,1\n")
    };

    let (code, out, err) = invoke(&["--out", "cov", "--layer", "e2e", "--others"], &host, None);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(out, "wrote cov/e2e-others.lcov\n");
    let calls = host.calls.borrow();
    assert!(
        calls.contains(&"cargo llvm-cov --no-report --workspace --locked --test e2e_x".to_owned()),
        "{calls:?}"
    );
    assert!(!calls.iter().any(|c| c.contains("bdd")), "{calls:?}");
}

#[test]
fn run_builds_the_end_to_end_targets_and_writes_no_lcov() {
    let host = host_with_bdd("");

    let (code, out, err) = invoke(&["--layer", "e2e", "--build"], &host, None);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(out, "built every e2e test target and ran no test\n");
    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo metadata --format-version 1 --no-deps --locked",
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report --workspace --locked --test bdd -- --tags @no-scenario",
            "cargo llvm-cov clean --profraw-only",
        ]
    );
    assert!(host.files.borrow().is_empty());

    let failing = FakeHost {
        fail_on: Some("--tags"),
        ..host_with_bdd("")
    };
    let (code, out, _) = invoke(&["--build", "--layer=e2e"], &failing, None);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
}

#[test]
fn run_measures_a_prebuilt_shard_without_a_clean_build() {
    let host = host_with_bdd("SF:/w/srs/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(
        &["--prebuilt", "--layer", "e2e", "--shard=2/6", "--out=cov"],
        &host,
        None,
    );

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(out, "wrote cov/e2e-2-of-6.lcov\n");
    let calls = host.calls.borrow();
    assert!(!calls.iter().any(|c| c.contains("clean --workspace")));
}

#[test]
fn run_refuses_a_build_or_a_prebuilt_it_cannot_use() {
    let host = host("");
    let alone = "--build goes without --shard, --others and --prebuilt";

    for (args, want) in [
        (&["--build"][..], "--build goes with --layer e2e"),
        (
            &["--layer", "unit", "--build"],
            "--build goes with --layer e2e",
        ),
        (&["--merge", "--build"], "--build goes with --layer e2e"),
        (&["--layer", "e2e", "--build", "--shard", "1/2"], alone),
        (&["--layer", "e2e", "--build", "--others"], alone),
        (&["--layer", "e2e", "--build", "--prebuilt"], alone),
        (&["--prebuilt"], "--prebuilt goes with --shard"),
        (
            &["--layer", "e2e", "--prebuilt"],
            "--prebuilt goes with --shard",
        ),
        (
            &["--layer", "e2e", "--others", "--prebuilt"],
            "--prebuilt goes with --shard",
        ),
        (
            &["--layer", "unit", "--shard", "1/2", "--prebuilt"],
            "--prebuilt goes with --layer e2e",
        ),
    ] {
        let (code, _, err) = invoke(args, &host, None);
        assert_eq!(code, EXIT_USAGE, "{args:?}");
        assert!(
            err.starts_with(&format!("coverage: {want}\n")),
            "{args:?}: {err}"
        );
    }
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn run_refuses_the_others_it_cannot_use() {
    let host = host("");

    for (args, want) in [
        (&["--others"][..], "--others goes with --layer e2e"),
        (
            &["--layer", "unit", "--others"],
            "--others goes with --layer e2e",
        ),
        (&["--merge", "--others"], "--others goes with --layer e2e"),
        (
            &["--crate", "srs", "--others"],
            "--others goes with --layer e2e",
        ),
        (
            &["--layer", "e2e", "--others", "--shard", "1/2"],
            "--shard and --others are one or the other",
        ),
    ] {
        let (code, _, err) = invoke(args, &host, None);
        assert_eq!(code, EXIT_USAGE, "{args:?}");
        assert!(err.contains(want), "{err}");
    }
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn run_refuses_a_shard_it_cannot_use() {
    let host = host("");

    for (args, want) in [
        (&["--shard"][..], "--shard needs K/N"),
        (
            &["--layer", "e2e", "--shard", "5/4"],
            r#"want K/N with 1 <= K <= N, not "5/4""#,
        ),
        (
            &["--layer", "e2e", "--shard", "x"],
            r#"want K/N with 1 <= K <= N, not "x""#,
        ),
        (&["--shard", "1/2"], "--shard goes with --layer unit or e2e"),
        (
            &["--layer", "integration", "--shard", "1/2"],
            "--shard goes with --layer unit or e2e",
        ),
        (
            &["--merge", "--shard", "1/2"],
            "--shard goes with --layer unit or e2e",
        ),
        (
            &["--shard", "1/2", "--crate=srs"],
            "--shard goes with --layer unit or e2e",
        ),
    ] {
        let (code, _, err) = invoke(args, &host, None);
        assert_eq!(code, EXIT_USAGE, "{args:?}");
        assert!(err.contains(want), "{err}");
    }
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn run_merges_the_layers_written_and_holds_the_floors() {
    let host = host("");
    host.files.borrow_mut().insert(
        "cov/unit.lcov".into(),
        "SF:/w/srs/src/lib.rs\nDA:1,1\nDA:2,0\n".into(),
    );
    host.files.borrow_mut().insert(
        "cov/e2e.lcov".into(),
        "SF:/w/srs/src/lib.rs\nDA:2,1\n".into(),
    );

    let (code, out, err) = invoke(&["--merge", "--out", "cov"], &host, None);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.contains("| srs | 2 | 50.0% | 0.0% | 50.0% | 100.0% |"),
        "{out}"
    );
    assert!(
        !host.calls.borrow().iter().any(|c| c.contains("llvm-cov")),
        "a merge runs no test"
    );

    let (code, _, err) = invoke(&["--merge"], &host, None);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("no <layer>.lcov under target/coverage"),
        "{err}"
    );
}

/// A workspace of two crates whose policy reads as the real one does:
/// entry points are left out of unit coverage, and every test layer
/// together has a floor above the unit one. `gate` has a unit floor of
/// its own.
const TWO_CRATES: &str = r#"{
  "workspace_root": "/w",
  "packages": [
    {"name": "srs", "manifest_path": "/w/tooling/srs/Cargo.toml", "targets": []},
    {"name": "gate", "manifest_path": "/w/tooling/gate/Cargo.toml", "targets": []}
  ],
  "metadata": {"coverage": {
    "exclude": "tests.rs$",
    "entry-points": ["src/main.rs"],
    "floors": {"all": 100, "unit": 99},
    "crates": {"gate": {"floors": {"unit": 50}}}
  }}
}"#;

fn host_of_two_crates(report: &str) -> FakeHost {
    FakeHost {
        metadata: TWO_CRATES.into(),
        ..host(report)
    }
}

#[test]
fn run_measures_one_crate_by_its_own_unit_tests_alone() {
    let report = "SF:/w/tooling/srs/src/lib.rs\nFN:1,f\nDA:1,1\nDA:2,3\nend_of_record\n";
    let host = host_of_two_crates(report);

    let (code, out, err) = invoke(
        &["--crate", "srs", "--out", "cov"],
        &host,
        Some(Path::new("summary.md")),
    );

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(
        out,
        "srs: 100.0% of its lines (2/2) run by its unit tests\n"
    );
    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo metadata --format-version 1 --no-deps --locked",
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report -p srs --locked --lib --bins",
            "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$ -p srs",
            "write cov/crate-srs.lcov",
        ],
        "no other command runs, no test is counted and no summary is written"
    );
    assert_eq!(
        host.files.borrow()[Path::new("cov/crate-srs.lcov")],
        report,
        "the report is written as it came"
    );
}

#[test]
fn run_names_the_lines_a_crate_s_unit_tests_miss_and_holds_its_unit_floor() {
    let host = host_of_two_crates(concat!(
        "SF:/w/tooling/srs/src/purge.rs\nDA:1,1\nDA:12,0\nDA:40,0\nDA:41,0\nDA:42,0\nDA:50,1\n",
        "SF:/w/tooling/srs/src/lib.rs\nDA:3,0\nDA:4,1\n",
        "SF:/w/tooling/srs/src/main.rs\nDA:1,0\n",
        "SF:/w/tooling/gate/src/lib.rs\nDA:1,0\n",
    ));

    let (code, out, err) = invoke(&["--crate=srs"], &host, None);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        concat!(
            "srs: 37.5% of its lines (3/8) run by its unit tests\n",
            "  tooling/srs/src/lib.rs: 3\n",
            "  tooling/srs/src/purge.rs: 12, 40-42\n",
        )
    );
    assert_eq!(
        err,
        "coverage: srs is at 37.5% of its lines (3/8) in its own unit tests, want 99%; \
         CI also counts the lines another crate's unit tests run\n"
    );
    assert!(
        host.files
            .borrow()
            .contains_key(Path::new("target/coverage/crate-srs.lcov"))
    );
}

#[test]
fn run_holds_one_crate_to_no_floor_but_its_own_unit_one() {
    let host = host_of_two_crates("SF:/w/tooling/gate/src/lib.rs\nDA:1,1\nDA:2,0\n");

    let (code, out, err) = invoke(&["--crate", "gate"], &host, None);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(
        out,
        "gate: 50.0% of its lines (1/2) run by its unit tests\n  tooling/gate/src/lib.rs: 2\n"
    );
}

#[test]
fn run_refuses_a_report_that_lists_no_line_of_the_crate() {
    let host = host_of_two_crates("SF:/w/tooling/gate/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(&["--crate", "srs"], &host, None);

    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            EXIT_FAILURE,
            "",
            "coverage: the lcov report lists no line of \"srs\", so its unit floor was not checked\n"
        )
    );
}

#[test]
fn run_counts_a_crate_whose_only_lines_are_an_entry_point_s_as_covered() {
    let host = host_of_two_crates("SF:/w/tooling/srs/src/main.rs\nDA:1,0\n");

    let (code, out, err) = invoke(&["--crate", "srs"], &host, None);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(
        out,
        "srs: 100.0% of its lines (0/0) run by its unit tests\n"
    );
}

#[test]
fn run_refuses_a_name_that_is_no_workspace_crate() {
    let host = host_of_two_crates("");

    let (code, out, err) = invoke(&["--crate", "x"], &host, None);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert_eq!(err, "coverage: no workspace crate \"x\"\n");
    assert_eq!(
        *host.calls.borrow(),
        ["cargo metadata --format-version 1 --no-deps --locked"],
        "it is refused before any llvm-cov command"
    );
}

#[test]
fn run_fails_when_a_crate_s_unit_tests_do() {
    let host = FakeHost {
        fail_on: Some("--lib"),
        ..host_of_two_crates("")
    };

    let (code, out, err) = invoke(&["--crate", "srs"], &host, None);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert_eq!(
        err,
        "coverage: cargo llvm-cov --no-report -p srs --locked --lib --bins: exit status: 1\n"
    );
}

#[test]
fn report_crate_gives_what_to_print_and_the_unit_floor_missed() {
    let plan = Plan::from_metadata(TWO_CRATES).unwrap();
    let report = |name, lcov| {
        let host = host_of_two_crates(lcov);
        report_crate(&host, &plan, name, Path::new("cov"))
    };

    assert_eq!(
        report("srs", "SF:/w/tooling/srs/src/lib.rs\nDA:1,1\nDA:2,0\n").unwrap(),
        (
            "srs: 50.0% of its lines (1/2) run by its unit tests\n  tooling/srs/src/lib.rs: 2\n"
                .to_owned(),
            vec![
                "coverage: srs is at 50.0% of its lines (1/2) in its own unit tests, want 99%; \
                 CI also counts the lines another crate's unit tests run"
                    .to_owned()
            ],
        )
    );
    assert_eq!(
        report("srs", "SF:/w/tooling/srs/src/lib.rs\nDA:1,1\n").unwrap(),
        (
            "srs: 100.0% of its lines (1/1) run by its unit tests\n".to_owned(),
            Vec::new()
        )
    );
    assert_eq!(report("x", "").unwrap_err(), r#"no workspace crate "x""#);
}

#[test]
fn run_explains_the_crate_mode() {
    let (code, out, _) = invoke(&["--help"], &host(""), None);

    assert_eq!(code, EXIT_OK);
    assert_eq!(
        out.split("\n\n").next(),
        Some(concat!(
            "usage: coverage [--out DIR] [--layer NAME [--shard K/N [--prebuilt] | --others | --build]\n",
            "                             | --crate NAME | --merge]"
        ))
    );
    let paragraph = out
        .split("\n\n")
        .find(|p| p.starts_with("--crate NAME "))
        .unwrap_or_default();
    for fact in [
        "DIR/crate-NAME.lcov",
        "--merge",
        "another crate's unit tests",
        "scripts/ci-local.sh",
    ] {
        assert!(paragraph.contains(fact), "{fact}: {paragraph}");
    }
}

#[test]
fn run_explains_the_build_and_the_prebuilt_shard() {
    let (code, out, _) = invoke(&["--help"], &host(""), None);

    assert_eq!(code, EXIT_OK);
    let paragraph = out
        .split("\n\n")
        .find(|p| p.starts_with("--build, "))
        .unwrap_or_default();
    for fact in ["--layer e2e", "writes no lcov", "--prebuilt, for --shard"] {
        assert!(paragraph.contains(fact), "{fact}: {paragraph}");
    }
}

/// What a second mode on the command line is refused with.
const ONE_MODE: &str = "coverage: --layer, --crate and --merge are one or the other, once\n";

#[test]
fn run_explains_its_command_line() {
    let host = host("");

    let (code, out, _) = invoke(&["--help"], &host, None);
    assert_eq!(code, EXIT_OK);
    assert!(out.starts_with("usage: coverage [--out DIR]"));
    assert!(
        out.contains(&format!("DIR ({OUT_DIR} by default)")),
        "{out}"
    );

    for (args, want) in [
        (&["--bogus"][..], r#"unexpected argument "--bogus""#),
        (&["--out"], "--out needs a directory"),
        (&["--layer"], "--layer needs a name"),
        (&["--layer", "end-to-end"], r#"no test layer "end-to-end""#),
        (
            &["--crate"],
            "coverage: --crate needs the name of a workspace crate\n",
        ),
        (&["--layer", "unit", "--merge"], ONE_MODE),
        (&["--merge", "--merge"], ONE_MODE),
        (&["--crate", "srs", "--merge"], ONE_MODE),
        (&["--layer", "unit", "--crate", "srs"], ONE_MODE),
        (&["--crate=srs", "--crate", "srs"], ONE_MODE),
    ] {
        let (code, _, err) = invoke(args, &host, None);
        assert_eq!(code, EXIT_USAGE, "{args:?}");
        assert!(err.contains(want), "{args:?}: {err}");
    }
    assert!(
        host.calls.borrow().is_empty(),
        "a wrong command line runs nothing"
    );
}

#[test]
fn run_measures_into_target_coverage_by_default() {
    let host = host("");

    invoke(&[], &host, None);

    assert!(
        host.files
            .borrow()
            .contains_key(Path::new("target/coverage/unit.lcov"))
    );
}

#[test]
fn run_reports_the_pyramid_s_shape() {
    let host = host("SF:/w/srs/src/lib.rs\nDA:1,1\n");

    let (code, out, err) = invoke(&[], &host, None);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.contains("Tests per test layer: unit 3, integration 2, end-to-end 1 (1 scenarios)"),
        "{out}"
    );
    assert!(
        host.calls
            .borrow()
            .contains(&"scenarios /w/features".to_owned())
    );
}

#[test]
fn run_fails_an_inverted_pyramid() {
    let host = FakeHost {
        scenarios: 5,
        ..host("SF:/w/srs/src/lib.rs\nDA:1,1\n")
    };

    let (code, _, err) = invoke(&[], &host, None);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("coverage: the test pyramid is inverted: unit 3, integration 2, end-to-end 5"),
        "{err}"
    );
}

#[test]
fn run_fails_when_the_tests_cannot_be_counted() {
    for needle in ["sources", "scenarios"] {
        let host = FakeHost {
            fail_on: Some(needle),
            ..host("SF:/w/srs/src/lib.rs\nDA:1,1\n")
        };
        let (code, _, err) = invoke(&[], &host, None);
        assert_eq!(code, EXIT_FAILURE, "{needle}");
        assert!(err.contains(&format!("{needle} /w")), "{needle}: {err}");
    }
}

#[test]
fn run_refuses_to_measure_inside_a_measurement() {
    let host = host("");
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = run(Vec::<String>::new(), &mut out, &mut err, &host, None, true);

    assert_eq!(code, EXIT_USAGE);
    assert!(
        String::from_utf8(err)
            .unwrap()
            .contains("refusing to recurse")
    );
    assert!(host.calls.borrow().is_empty());
}
