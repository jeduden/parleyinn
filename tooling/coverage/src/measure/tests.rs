use super::*;
use crate::plan::Crate;
use crate::tests::FakeHost;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn plan() -> Plan {
    Plan {
        targets: BTreeMap::from([
            (TestLayer::Integration, vec!["gates".to_owned()]),
            (
                TestLayer::EndToEnd,
                vec!["bdd".to_owned(), "e2e_x".to_owned()],
            ),
        ]),
        exclude: "tests.rs$".into(),
        ..Plan::default()
    }
}

fn host(reports: &[&str]) -> FakeHost {
    FakeHost {
        reports: std::cell::RefCell::new(reports.iter().map(|r| (*r).to_owned()).collect()),
        ..FakeHost::default()
    }
}

#[test]
fn test_args_select_each_layer_s_targets() {
    let plan = plan();
    let joined = |l| test_args(&plan, l).map(|a| a.join(" "));

    assert_eq!(
        joined(TestLayer::Unit).unwrap(),
        "llvm-cov --no-report --workspace --locked --lib --bins"
    );
    assert_eq!(
        joined(TestLayer::Integration).unwrap(),
        "llvm-cov --no-report --workspace --locked --test gates"
    );
    assert_eq!(
        joined(TestLayer::EndToEnd).unwrap(),
        "llvm-cov --no-report --workspace --locked --test bdd --test e2e_x"
    );
    assert!(test_args(&Plan::default(), TestLayer::EndToEnd).is_none());
}

#[test]
fn report_args_leave_the_excluded_files_out() {
    assert_eq!(
        report_args(&plan()).join(" "),
        "llvm-cov report --lcov --ignore-filename-regex tests.rs$"
    );
    assert_eq!(
        report_args(&Plan::default()).join(" "),
        "llvm-cov report --lcov"
    );
}

#[test]
fn measure_runs_each_layer_on_fresh_profiles() {
    let host = host(&["SF:/w/a.rs\nDA:1,1\nDA:2,0\n", "SF:/w/a.rs\nDA:2,3\n", ""]);

    let layers = measure(&host, &plan(), Path::new("out")).unwrap();

    assert_eq!(
        layers.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        TestLayer::ALL
    );
    assert_eq!(layers[1].1[&PathBuf::from("/w/a.rs")][&2], 3);
    let calls = host.calls.borrow();
    assert_eq!(calls[0], "cargo llvm-cov clean --workspace");
    assert_eq!(
        calls[1],
        "cargo llvm-cov --no-report --workspace --locked --lib --bins"
    );
    assert_eq!(
        calls[2],
        "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$"
    );
    assert_eq!(calls[3], "write out/unit.lcov");
    assert_eq!(calls[4], "cargo llvm-cov clean --profraw-only");
    assert_eq!(calls.last().unwrap(), "write out/all.lcov");
    assert_eq!(
        host.files.borrow()[&PathBuf::from("out/all.lcov")],
        "SF:/w/a.rs\nDA:1,1\nDA:2,3\nend_of_record\n"
    );
}

#[test]
fn measure_skips_a_layer_without_tests() {
    let host = host(&["SF:/w/a.rs\nDA:1,1\n"]);

    let layers = measure(&host, &Plan::default(), Path::new("out")).unwrap();

    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].0, TestLayer::Unit);
}

#[test]
fn measure_stops_at_the_first_failure() {
    let failing = FakeHost {
        fail_on: Some("--lib"),
        ..host(&[])
    };
    assert!(
        measure(&failing, &plan(), Path::new("out"))
            .unwrap_err()
            .contains("--lib --bins: exit status: 1")
    );

    let malformed = host(&["SF:a\nDA:x\n"]);
    assert!(
        measure(&malformed, &plan(), Path::new("out"))
            .unwrap_err()
            .starts_with("lcov line 2: ")
    );
}

#[test]
fn measure_layer_runs_one_layer_on_a_fresh_build() {
    let host = host(&["SF:/w/a.rs\nDA:2,3\n"]);

    let lines = measure_layer(
        &host,
        &plan(),
        TestLayer::Integration,
        Part::Whole,
        Path::new("out"),
    )
    .unwrap()
    .unwrap();

    assert_eq!(lines[&PathBuf::from("/w/a.rs")][&2], 3);
    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report --workspace --locked --test gates",
            "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$",
            "write out/integration.lcov",
        ]
    );
    assert!(
        measure_layer(
            &host,
            &Plan::default(),
            TestLayer::EndToEnd,
            Part::Whole,
            Path::new("out")
        )
        .unwrap()
        .is_none(),
        "a layer without tests is nothing to measure"
    );
}

#[test]
fn with_unit_tests_selects_the_libraries_and_the_executables() {
    assert_eq!(
        with_unit_tests(words(&["llvm-cov"])),
        words(&["llvm-cov", "--lib", "--bins"])
    );
}

#[test]
fn a_crate_s_commands_select_it_alone() {
    assert_eq!(
        crate_test_args("srs").join(" "),
        "llvm-cov --no-report -p srs --locked --lib --bins"
    );
    assert_eq!(
        crate_report_args(&plan(), "srs").join(" "),
        "llvm-cov report --lcov --ignore-filename-regex tests.rs$ -p srs"
    );
    assert_eq!(
        crate_report_args(&Plan::default(), "srs").join(" "),
        "llvm-cov report --lcov -p srs"
    );
}

#[test]
fn a_crate_s_file_is_named_for_the_crate_and_no_layer() {
    assert_eq!(crate_file_name("srs"), "crate-srs.lcov");
    assert_eq!(TestLayer::from_name("crate"), None);
}

#[test]
fn export_lcov_writes_the_report_as_it_came_and_reads_it() {
    let report = "SF:/w/a.rs\nFN:1,f\nDA:2,3\nend_of_record\n";
    let good = host(&[report]);

    let lines = export_lcov(
        &good,
        &words(&["llvm-cov", "report"]),
        Path::new("out/x.lcov"),
    )
    .unwrap();

    assert_eq!(lines, lcov::parse("SF:/w/a.rs\nDA:2,3\n").unwrap());
    assert_eq!(
        *good.calls.borrow(),
        ["cargo llvm-cov report", "write out/x.lcov"]
    );
    assert_eq!(good.files.borrow()[Path::new("out/x.lcov")], report);

    let malformed = host(&["SF:a\nDA:x\n"]);
    assert_eq!(
        export_lcov(&malformed, &[], Path::new("out/x.lcov")).unwrap_err(),
        r#"lcov line 2: malformed record "DA:x""#
    );
    assert_eq!(
        malformed
            .files
            .borrow()
            .get(Path::new("out/x.lcov"))
            .map(String::as_str),
        Some("SF:a\nDA:x\n"),
        "a report that cannot be read is still written, to look into"
    );
}

/// A plan whose workspace holds the crate `srs`.
fn plan_with_srs() -> Plan {
    Plan {
        crates: vec![Crate {
            name: "srs".into(),
            dir: "/w/srs".into(),
        }],
        ..plan()
    }
}

#[test]
fn measure_crate_runs_its_unit_tests_alone_on_a_fresh_build() {
    let report = "SF:/w/srs/src/lib.rs\nFN:1,f\nDA:2,3\nend_of_record\n";
    let host = host(&[report]);

    let lines = measure_crate(&host, &plan_with_srs(), "srs", Path::new("out")).unwrap();

    assert_eq!(
        lines,
        lcov::parse("SF:/w/srs/src/lib.rs\nDA:2,3\n").unwrap()
    );
    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report -p srs --locked --lib --bins",
            "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$ -p srs",
            "write out/crate-srs.lcov",
        ]
    );
    assert_eq!(host.files.borrow()[Path::new("out/crate-srs.lcov")], report);
}

#[test]
fn measure_crate_refuses_a_name_outside_the_workspace_before_any_command() {
    let host = host(&[]);

    let err = measure_crate(&host, &plan_with_srs(), "x", Path::new("out")).unwrap_err();

    assert_eq!(err, r#"no workspace crate "x""#);
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn measure_crate_stops_at_the_first_failure() {
    let steps = [
        "cargo llvm-cov clean --workspace",
        "cargo llvm-cov --no-report -p srs --locked --lib --bins",
        "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$ -p srs",
        "write out/crate-srs.lcov",
    ];
    for (step, words) in steps.into_iter().enumerate() {
        let host = FakeHost {
            fail_on: Some(words),
            ..host(&["SF:/w/srs/src/lib.rs\nDA:1,1\n"])
        };

        let err = measure_crate(&host, &plan_with_srs(), "srs", Path::new("out")).unwrap_err();

        assert_eq!(err, format!("{words}: exit status: 1"));
        let mut calls = steps[..=step].to_vec();
        let lenient = format!("{words} --failure-mode all");
        if words.starts_with("cargo llvm-cov report") {
            calls.push(&lenient);
        }
        assert_eq!(*host.calls.borrow(), calls);
    }
}

#[test]
fn merge_layers_reads_what_was_written_and_skips_a_missing_layer() {
    let host = host(&[]);
    host.files.borrow_mut().insert(
        PathBuf::from("out/unit.lcov"),
        "SF:/w/a.rs\nDA:1,1\nDA:2,0\n".into(),
    );
    host.files
        .borrow_mut()
        .insert(PathBuf::from("out/e2e.lcov"), "SF:/w/a.rs\nDA:2,3\n".into());

    let layers = merge_layers(&host, Path::new("out")).unwrap();

    assert_eq!(
        layers.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        [TestLayer::Unit, TestLayer::EndToEnd]
    );
    assert_eq!(
        host.files.borrow()[&PathBuf::from("out/all.lcov")],
        "SF:/w/a.rs\nDA:1,1\nDA:2,3\nend_of_record\n"
    );
    assert!(
        !host.calls.borrow().iter().any(|c| c.starts_with("cargo")),
        "a merge runs no cargo"
    );
}

#[test]
fn merge_layers_passes_the_file_of_one_crate_by() {
    let unit = "SF:/w/a.rs\nDA:1,1\nDA:2,0\n";
    // A layer's own files end so: `e2e-others.lcov`, `e2e-2-of-4.lcov`.
    for name in ["others", "2-of-4"] {
        let host = host(&[]);
        host.files.borrow_mut().extend([
            (PathBuf::from("out/unit.lcov"), unit.to_owned()),
            (
                Path::new("out").join(crate_file_name(name)),
                "SF:/w/a.rs\nDA:2,5\nSF:/w/b.rs\nDA:1,1\n".to_owned(),
            ),
        ]);

        let layers = merge_layers(&host, Path::new("out"));

        assert_eq!(
            layers,
            Ok(vec![(TestLayer::Unit, lcov::parse(unit).unwrap())]),
            "{name}"
        );
        assert_eq!(
            *host.calls.borrow(),
            [
                "files out",
                "read out/unit.lcov",
                "read out/integration.lcov",
                "read out/e2e.lcov",
                "write out/all.lcov",
            ],
            "{name}"
        );
    }
}

#[test]
fn merge_layers_refuses_nothing_to_merge_and_a_bad_file() {
    let empty = host(&[]);
    assert_eq!(
        merge_layers(&empty, Path::new("out")).unwrap_err(),
        "no <layer>.lcov under out"
    );

    let malformed = host(&[]);
    malformed
        .files
        .borrow_mut()
        .insert(PathBuf::from("out/unit.lcov"), "SF:a\nDA:x\n".into());
    assert!(
        merge_layers(&malformed, Path::new("out"))
            .unwrap_err()
            .starts_with("lcov line 2: ")
    );

    let unreadable = FakeHost {
        fail_on: Some("read out/unit.lcov"),
        ..host(&[])
    };
    assert!(
        merge_layers(&unreadable, Path::new("out"))
            .unwrap_err()
            .contains("read out/unit.lcov")
    );
}

fn shard(index: u64, total: u64) -> Shard {
    Shard { index, total }
}

#[test]
fn a_shard_reads_k_of_n_and_names_its_file() {
    assert_eq!("2/4".parse::<Shard>().unwrap(), shard(2, 4));
    for bad in [
        "", "2", "0/4", "5/4", "1/0", "+1/4", "-1/4", "a/4", "1/b", "1/",
    ] {
        assert_eq!(
            bad.parse::<Shard>().unwrap_err(),
            format!("want K/N with 1 <= K <= N, not {bad:?}")
        );
    }
    assert_eq!(
        shard_file_name(TestLayer::EndToEnd, shard(2, 4)),
        "e2e-2-of-4.lcov"
    );
}

#[test]
fn a_shard_file_name_is_read_back_for_its_layer_only() {
    let e2e = TestLayer::EndToEnd;

    assert_eq!(
        shard_from_file_name(e2e, "e2e-3-of-4.lcov"),
        Some(shard(3, 4))
    );
    for other in [
        "e2e.lcov",
        "e2e-3-of-4",
        "e2e-0-of-4.lcov",
        "e2e-5-of-4.lcov",
        "e2e-x-of-4.lcov",
        "e2e-3.lcov",
        "unit-3-of-4.lcov",
        "all.lcov",
    ] {
        assert_eq!(shard_from_file_name(e2e, other), None, "{other}");
    }
}

#[test]
fn test_runs_without_a_shard_are_the_layer_s_one_command() {
    let plan = plan();

    assert_eq!(
        test_runs(&plan, TestLayer::EndToEnd, Part::Whole).unwrap(),
        [test_args(&plan, TestLayer::EndToEnd).unwrap()]
    );
    assert!(
        test_runs(&Plan::default(), TestLayer::EndToEnd, Part::Whole)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn test_runs_give_every_shard_the_other_targets_build_and_no_run_of_them() {
    let plan = plan();
    let joined = |index| {
        test_runs(&plan, TestLayer::EndToEnd, Part::Shard(shard(index, 4)))
            .unwrap()
            .iter()
            .map(|a| a.join(" "))
            .collect::<Vec<_>>()
    };

    for index in 1..=4 {
        assert_eq!(
            joined(index),
            [
                "llvm-cov --no-report --workspace --locked --test e2e_x -- --list".to_owned(),
                format!(
                    "llvm-cov --no-report --workspace --locked --test bdd -- --shard {index}/4"
                )
            ]
        );
    }
}

#[test]
fn test_runs_with_only_bdd_run_it_alone_in_a_shard() {
    let plan = Plan {
        targets: BTreeMap::from([(TestLayer::EndToEnd, vec!["bdd".to_owned()])]),
        ..Plan::default()
    };

    let runs = test_runs(&plan, TestLayer::EndToEnd, Part::Shard(shard(1, 2))).unwrap();

    assert_eq!(runs.len(), 1);
}

#[test]
fn test_runs_of_a_prebuilt_shard_run_bdd_alone() {
    let prebuilt = Part::Prebuilt(shard(3, 4));

    assert_eq!(
        test_runs(&plan(), TestLayer::EndToEnd, prebuilt).unwrap(),
        [bdd_args(&["--shard", "3/4"])]
    );
    assert_eq!(
        test_runs(&plan(), TestLayer::Integration, prebuilt).unwrap_err(),
        "no bdd target in the integration test layer to shard"
    );
}

#[test]
fn bdd_args_hand_the_scenario_runner_its_arguments() {
    assert_eq!(
        bdd_args(&["--shard", "1/2"]).join(" "),
        "llvm-cov --no-report --workspace --locked --test bdd -- --shard 1/2"
    );
}

#[test]
fn list_args_build_the_targets_beside_bdd_when_there_are_any() {
    assert_eq!(
        list_args(&words(&["a", "b"])).unwrap().join(" "),
        "llvm-cov --no-report --workspace --locked --test a --test b -- --list"
    );
    assert_eq!(list_args(&[]), None);
}

#[test]
fn test_runs_of_the_others_run_the_targets_beside_bdd_alone() {
    assert_eq!(
        test_runs(&plan(), TestLayer::EndToEnd, Part::Others).unwrap(),
        [words(&[
            "llvm-cov",
            "--no-report",
            "--workspace",
            "--locked",
            "--test",
            "e2e_x"
        ])]
    );
    assert_eq!(
        test_runs(&plan(), TestLayer::Integration, Part::Others).unwrap_err(),
        "no bdd target in the integration test layer to set apart"
    );
    let only_bdd = Plan {
        targets: BTreeMap::from([(TestLayer::EndToEnd, vec!["bdd".to_owned()])]),
        ..Plan::default()
    };
    assert_eq!(
        test_runs(&only_bdd, TestLayer::EndToEnd, Part::Others).unwrap_err(),
        "no e2e targets beside bdd to measure"
    );
}

#[test]
fn test_runs_refuse_a_shard_that_has_nothing_to_divide() {
    let sharded = Part::Shard(shard(1, 2));

    assert_eq!(
        test_runs(&plan(), TestLayer::Integration, sharded).unwrap_err(),
        "no bdd target in the integration test layer to shard"
    );
    assert_eq!(
        test_runs(&Plan::default(), TestLayer::EndToEnd, sharded).unwrap_err(),
        "no bdd target in the e2e test layer to shard"
    );
    let no_bdd = Plan {
        targets: BTreeMap::from([(TestLayer::EndToEnd, vec!["e2e_x".to_owned()])]),
        ..Plan::default()
    };
    assert!(test_runs(&no_bdd, TestLayer::EndToEnd, sharded).is_err());
}

/// A plan of the crates `names`, in the order given.
fn plan_of(names: &[&str]) -> Plan {
    Plan {
        crates: names
            .iter()
            .map(|n| Crate {
                name: (*n).to_owned(),
                dir: PathBuf::from("/w").join(n),
            })
            .collect(),
        ..Plan::default()
    }
}

#[test]
fn test_runs_of_a_unit_shard_select_every_nth_crate_by_name() {
    let plan = plan_of(&["e", "b", "a", "d", "c"]);
    let joined = |index| {
        test_runs(&plan, TestLayer::Unit, Part::Shard(shard(index, 2)))
            .unwrap()
            .iter()
            .map(|a| a.join(" "))
            .collect::<Vec<_>>()
    };

    assert_eq!(
        joined(1),
        ["llvm-cov --no-report --locked -p a -p c -p e --lib --bins"]
    );
    assert_eq!(
        joined(2),
        ["llvm-cov --no-report --locked -p b -p d --lib --bins"]
    );
}

#[test]
fn test_runs_refuse_a_unit_shard_with_no_crate() {
    // With no `-p`, cargo would run the whole workspace instead.
    let err = test_runs(&plan_of(&["a"]), TestLayer::Unit, Part::Shard(shard(2, 2))).unwrap_err();

    assert_eq!(err, "no crate for unit shard 2 of 2: the workspace has 1");
}

#[test]
fn test_runs_refuse_a_prebuilt_unit_shard_and_unit_others() {
    let plan = plan_of(&["a", "b"]);

    for part in [Part::Prebuilt(shard(1, 2)), Part::Others] {
        assert!(test_runs(&plan, TestLayer::Unit, part).is_err(), "{part:?}");
    }
}

#[test]
fn merge_layers_adds_unit_shards_up_without_an_others_file() {
    let host = host(&[]);
    for index in 1..=2 {
        host.files.borrow_mut().insert(
            PathBuf::from(format!("out/unit-{index}-of-2.lcov")),
            format!("SF:/w/a.rs\nDA:{index},1\nDA:9,1\n"),
        );
    }

    let layers = merge_layers(&host, Path::new("out")).unwrap();

    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].0, TestLayer::Unit);
    assert_eq!(
        host.files.borrow()[&PathBuf::from("out/unit.lcov")],
        "SF:/w/a.rs\nDA:1,1\nDA:2,1\nDA:9,2\nend_of_record\n"
    );
}

#[test]
fn merge_layers_refuses_a_missing_unit_shard() {
    let host = host(&[]);
    host.files.borrow_mut().insert(
        PathBuf::from("out/unit-2-of-2.lcov"),
        "SF:/w/a.rs\nDA:1,1\n".into(),
    );

    assert_eq!(
        merge_layers(&host, Path::new("out")).unwrap_err(),
        "the unit shards under out lack shard 1 of 2"
    );
}

#[test]
fn measure_layer_writes_a_shard_to_its_own_file() {
    let host = host(&["SF:/w/a.rs\nDA:2,3\n"]);

    measure_layer(
        &host,
        &plan(),
        TestLayer::EndToEnd,
        Part::Shard(shard(2, 4)),
        Path::new("out"),
    )
    .unwrap()
    .unwrap();

    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report --workspace --locked --test e2e_x -- --list",
            "cargo llvm-cov --no-report --workspace --locked --test bdd -- --shard 2/4",
            "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$",
            "write out/e2e-2-of-4.lcov",
        ]
    );
}

#[test]
fn measure_layer_runs_a_prebuilt_shard_on_the_build_it_finds() {
    let host = host(&["SF:/w/a.rs\nDA:2,3\n"]);

    measure_layer(
        &host,
        &plan(),
        TestLayer::EndToEnd,
        Part::Prebuilt(shard(2, 4)),
        Path::new("out"),
    )
    .unwrap()
    .unwrap();

    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo llvm-cov clean --profraw-only",
            "cargo llvm-cov --no-report --workspace --locked --test bdd -- --shard 2/4",
            "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$",
            "write out/e2e-2-of-4.lcov",
        ]
    );
}

#[test]
fn build_builds_every_end_to_end_target_and_leaves_no_profile() {
    let host = host(&[]);

    build(&host, &plan()).unwrap();

    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report --workspace --locked --test e2e_x -- --list",
            "cargo llvm-cov --no-report --workspace --locked --test bdd -- --tags @no-scenario",
            "cargo llvm-cov clean --profraw-only",
        ]
    );
}

#[test]
fn build_with_only_bdd_builds_it_alone() {
    let plan = Plan {
        targets: BTreeMap::from([(TestLayer::EndToEnd, vec!["bdd".to_owned()])]),
        ..Plan::default()
    };

    assert_eq!(
        build_runs(&plan).unwrap(),
        [words(&[
            "llvm-cov",
            "--no-report",
            "--workspace",
            "--locked",
            "--test",
            "bdd",
            "--",
            "--tags",
            "@no-scenario"
        ])]
    );
}

#[test]
fn build_refuses_a_workspace_without_bdd_before_any_command() {
    let host = host(&[]);

    assert_eq!(
        build(&host, &Plan::default()).unwrap_err(),
        "no bdd target in the e2e test layer to build"
    );
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn build_stops_at_the_first_failure() {
    let steps = [
        "cargo llvm-cov clean --workspace",
        "cargo llvm-cov --no-report --workspace --locked --test e2e_x -- --list",
        "cargo llvm-cov --no-report --workspace --locked --test bdd -- --tags @no-scenario",
        "cargo llvm-cov clean --profraw-only",
    ];
    for (step, words) in steps.into_iter().enumerate() {
        let host = FakeHost {
            fail_on: Some(words),
            ..host(&[])
        };

        let err = build(&host, &plan()).unwrap_err();

        assert_eq!(err, format!("{words}: exit status: 1"));
        assert_eq!(*host.calls.borrow(), steps[..=step]);
    }
}

#[test]
fn measure_layer_refuses_a_shard_of_another_layer_before_running_it() {
    let host = host(&[]);

    let err = measure_layer(
        &host,
        &plan(),
        TestLayer::Integration,
        Part::Shard(shard(1, 2)),
        Path::new("out"),
    )
    .unwrap_err();

    assert_eq!(err, "no bdd target in the integration test layer to shard");
    assert_eq!(*host.calls.borrow(), ["cargo llvm-cov clean --workspace"]);
}

#[test]
fn measure_layer_writes_the_others_to_their_own_file() {
    let host = host(&["SF:/w/a.rs\nDA:2,3\n"]);

    measure_layer(
        &host,
        &plan(),
        TestLayer::EndToEnd,
        Part::Others,
        Path::new("out"),
    )
    .unwrap()
    .unwrap();

    assert_eq!(
        *host.calls.borrow(),
        [
            "cargo llvm-cov clean --workspace",
            "cargo llvm-cov --no-report --workspace --locked --test e2e_x",
            "cargo llvm-cov report --lcov --ignore-filename-regex tests.rs$",
            "write out/e2e-others.lcov",
        ]
    );
}

#[test]
fn a_part_names_its_file() {
    let e2e = TestLayer::EndToEnd;

    assert_eq!(part_file_name(e2e, Part::Whole), "e2e.lcov");
    assert_eq!(
        part_file_name(e2e, Part::Shard(shard(2, 4))),
        "e2e-2-of-4.lcov"
    );
    assert_eq!(
        part_file_name(e2e, Part::Prebuilt(shard(2, 4))),
        "e2e-2-of-4.lcov"
    );
    assert_eq!(part_file_name(e2e, Part::Others), "e2e-others.lcov");
}

#[test]
fn the_others_file_is_named_for_its_layer() {
    assert_eq!(others_file_name(TestLayer::EndToEnd), "e2e-others.lcov");
    assert_eq!(
        others_file_name(TestLayer::Integration),
        "integration-others.lcov"
    );
}

#[test]
fn the_others_are_the_end_to_end_targets_beside_bdd() {
    assert_eq!(
        others(&plan(), TestLayer::EndToEnd, "shard").unwrap(),
        ["e2e_x"]
    );
    assert_eq!(
        others(&plan(), TestLayer::Integration, "divide").unwrap_err(),
        "no bdd target in the integration test layer to divide"
    );
}

#[test]
fn with_targets_names_each_target_after_the_base_arguments() {
    assert_eq!(
        with_targets(&words(&["a", "b"])),
        words(&[
            "llvm-cov",
            "--no-report",
            "--workspace",
            "--locked",
            "--test",
            "a",
            "--test",
            "b"
        ])
    );
    assert_eq!(with_targets(&[]), base_args());
}

/// A host holding the e2e shards `present` of `total`, each counting
/// its own line and line 9 once, and the others' file, which counts
/// line 8 eight times and line 9 once.
fn with_shards(total: u64, present: &[u64]) -> FakeHost {
    let host = host(&[]);
    for index in present {
        host.files.borrow_mut().insert(
            PathBuf::from(format!("out/e2e-{index}-of-{total}.lcov")),
            format!("SF:/w/a.rs\nDA:{index},{index}\nDA:9,1\n"),
        );
    }
    host.files.borrow_mut().insert(
        PathBuf::from("out/e2e-others.lcov"),
        "SF:/w/a.rs\nDA:8,8\nDA:9,1\n".into(),
    );
    host
}

#[test]
fn merge_layers_adds_the_shards_of_a_layer_up() {
    let host = with_shards(3, &[3, 1, 2]);
    host.files.borrow_mut().insert(
        PathBuf::from("out/unit.lcov"),
        "SF:/w/a.rs\nDA:1,1\n".into(),
    );
    // A merge an earlier run left is replaced, not read.
    host.files.borrow_mut().insert(
        PathBuf::from("out/e2e.lcov"),
        "SF:/w/stale.rs\nDA:1,1\n".into(),
    );

    let layers = merge_layers(&host, Path::new("out")).unwrap();

    assert_eq!(
        layers.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        [TestLayer::Unit, TestLayer::EndToEnd]
    );
    let merged = "SF:/w/a.rs\nDA:1,1\nDA:2,2\nDA:3,3\nDA:8,8\nDA:9,4\nend_of_record\n";
    assert_eq!(host.files.borrow()[&PathBuf::from("out/e2e.lcov")], merged);
    assert_eq!(layers[1].1[&PathBuf::from("/w/a.rs")][&9], 4);
    assert_eq!(layers[1].1.len(), 1, "the stale merge is no part of it");
}

#[test]
fn merge_layers_refuses_shards_that_are_not_all_there() {
    let missing = with_shards(4, &[1, 2, 4]);
    assert_eq!(
        merge_layers(&missing, Path::new("out")).unwrap_err(),
        "the e2e shards under out lack shard 3 of 4"
    );

    let mixed = with_shards(4, &[1, 2, 3, 4]);
    mixed.files.borrow_mut().insert(
        PathBuf::from("out/e2e-1-of-2.lcov"),
        "SF:/w/a.rs\nDA:1,1\n".into(),
    );
    assert!(
        merge_layers(&mixed, Path::new("out"))
            .unwrap_err()
            .contains("disagree on their count: ")
    );

    for bad in ["out/e2e-1-of-1.lcov", "out/e2e-others.lcov"] {
        let malformed = with_shards(1, &[1]);
        malformed
            .files
            .borrow_mut()
            .insert(PathBuf::from(bad), "SF:a\nDA:x\n".into());
        assert!(
            merge_layers(&malformed, Path::new("out"))
                .unwrap_err()
                .starts_with("lcov line 2: "),
            "{bad}"
        );
    }
}

#[test]
fn merge_layers_refuses_shards_without_the_others_and_the_others_alone() {
    let without_others = with_shards(2, &[1, 2]);
    without_others
        .files
        .borrow_mut()
        .remove(Path::new("out/e2e-others.lcov"));
    assert_eq!(
        merge_layers(&without_others, Path::new("out")).unwrap_err(),
        "the e2e shards under out lack e2e-others.lcov, the targets beside bdd"
    );

    let others_alone = with_shards(2, &[]);
    assert_eq!(
        merge_layers(&others_alone, Path::new("out")).unwrap_err(),
        "out/e2e-others.lcov has no e2e shards beside it"
    );
}

#[test]
fn render_writes_lines_back_as_lcov() {
    let lines = crate::lcov::parse("SF:b\nDA:2,0\nSF:a\nDA:1,1\n").unwrap();

    assert_eq!(
        render(&lines),
        "SF:a\nDA:1,1\nend_of_record\nSF:b\nDA:2,0\nend_of_record\n"
    );
}
