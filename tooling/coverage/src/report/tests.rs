use super::*;
use crate::lcov::parse;
use crate::plan::{Crate, Floors};
use std::collections::BTreeMap;

fn plan() -> Plan {
    Plan {
        crates: vec![
            Crate {
                name: "srs".into(),
                dir: "/w/srs".into(),
            },
            Crate {
                name: "gate".into(),
                dir: "/w/gate".into(),
            },
        ],
        floors: Floors {
            all: Some(100.0),
            unit: Some(90.0),
            ..Floors::default()
        },
        crate_floors: BTreeMap::from([(
            "gate".to_owned(),
            Floors {
                unit: Some(50.0),
                ..Floors::default()
            },
        )]),
        entry_points: vec!["src/main.rs".into()],
        root: "/w".into(),
        ..Plan::default()
    }
}

fn layers() -> Vec<(TestLayer, Lines)> {
    vec![
        (
            TestLayer::Unit,
            parse("SF:/w/srs/src/lib.rs\nDA:1,1\nDA:2,1\nDA:3,0\nSF:/w/gate/src/main.rs\nDA:1,0\n")
                .unwrap(),
        ),
        (
            TestLayer::Integration,
            parse("SF:/w/srs/src/lib.rs\nDA:3,4\n").unwrap(),
        ),
        (
            TestLayer::EndToEnd,
            parse("SF:/w/gate/src/main.rs\nDA:1,1\nSF:/elsewhere/x.rs\nDA:1,1\n").unwrap(),
        ),
    ]
}

fn rows() -> Vec<Row> {
    let layers = layers();
    let all = crate::lcov::merge(layers.iter().map(|(_, l)| l));
    tally(&plan(), &layers, &all)
}

#[test]
fn tally_counts_each_crate_s_lines_per_layer() {
    assert_eq!(
        rows(),
        [
            Row {
                name: "gate".into(),
                lines: 1,
                own_lines: 0,
                by_layer: [0, 0, 1],
                all: 1
            },
            Row {
                name: "srs".into(),
                lines: 3,
                own_lines: 3,
                by_layer: [2, 1, 0],
                all: 3
            },
        ]
    );
}

#[test]
fn the_table_has_a_row_per_crate_and_one_for_the_workspace() {
    let table = table(&rows());

    assert!(
        table.starts_with("| Crate | Lines | Unit | Integration | End-to-end | All |\n"),
        "{table}"
    );
    assert!(
        table.contains("| srs | 3 | 66.7% | 33.3% | 0.0% | 100.0% |"),
        "{table}"
    );
    assert!(
        table.contains("| **workspace** | 4 | 66.7% | 33.3% | 25.0% | 100.0% |"),
        "{table}"
    );
}

#[test]
fn shortfalls_name_each_floor_a_crate_misses() {
    assert_eq!(
        shortfalls(&plan(), &rows()),
        ["coverage: srs is at 66.7% of its lines (2/3) in the unit test layer, want 90%",]
    );

    let bare = Row {
        name: "x".into(),
        lines: 4,
        own_lines: 4,
        by_layer: [4, 0, 0],
        all: 3,
    };
    assert_eq!(
        shortfalls(&plan(), &[bare]),
        ["coverage: x is at 75.0% of its lines (3/4) in every test layer together, want 100%"]
    );
}

#[test]
fn shortfalls_list_each_test_layer_and_then_all_of_them_row_by_row() {
    let plan = Plan {
        floors: Floors {
            all: Some(100.0),
            unit: Some(90.0),
            integration: Some(80.0),
            e2e: Some(70.5),
        },
        ..Plan::default()
    };
    let row = |name: &str| Row {
        name: name.into(),
        lines: 5,
        own_lines: 4,
        by_layer: [1, 2, 3],
        all: 4,
    };

    assert_eq!(
        shortfalls(&plan, &[row("a"), row("b")]),
        [
            "coverage: a is at 25.0% of its lines (1/4) in the unit test layer, want 90%",
            "coverage: a is at 50.0% of its lines (2/4) in the integration test layer, want 80%",
            "coverage: a is at 60.0% of its lines (3/5) in the e2e test layer, want 70.5%",
            "coverage: a is at 80.0% of its lines (4/5) in every test layer together, want 100%",
            "coverage: b is at 25.0% of its lines (1/4) in the unit test layer, want 90%",
            "coverage: b is at 50.0% of its lines (2/4) in the integration test layer, want 80%",
            "coverage: b is at 60.0% of its lines (3/5) in the e2e test layer, want 70.5%",
            "coverage: b is at 80.0% of its lines (4/5) in every test layer together, want 100%",
        ]
    );
}

#[test]
fn no_lines_count_as_fully_covered() {
    assert!((percent(0, 0) - 100.0).abs() < f64::EPSILON);
    assert!((percent(1, 4) - 25.0).abs() < f64::EPSILON);
    assert!((ratio(usize::MAX) - f64::from(u32::MAX)).abs() < f64::EPSILON);
}

#[test]
fn an_entry_point_counts_only_for_the_end_to_end_layer() {
    let gate = &rows()[0];

    assert_eq!(
        (
            gate.measured(TestLayer::Unit),
            gate.measured(TestLayer::EndToEnd)
        ),
        (0, 1)
    );
    assert!(table(&rows()).contains("| gate | 1 | 100.0% | 100.0% | 100.0% | 100.0% |"));
}

#[test]
fn row_of_gives_the_row_of_a_crate_that_has_one() {
    assert_eq!(row_of(rows(), "srs").as_ref(), Some(&rows()[1]));
    assert_eq!(row_of(rows(), "x"), None);
}

#[test]
fn unit_line_gives_a_crate_s_own_lines_run_by_its_unit_tests() {
    // 20 lines of an entry point, which unit coverage leaves out.
    let line = |own_lines, ran| {
        unit_line(&Row {
            name: "store".into(),
            lines: own_lines + 20,
            own_lines,
            by_layer: [ran, 7, 20],
            all: ran + 20,
        })
    };

    assert_eq!(
        line(3464, 3451),
        "store: 99.6% of its lines (3451/3464) run by its unit tests"
    );
    assert_eq!(
        line(0, 0),
        "store: 100.0% of its lines (0/0) run by its unit tests"
    );
}

#[test]
fn missed_lines_name_the_counted_files_of_one_crate_by_path() {
    let unit = parse(concat!(
        "SF:/w/srs/src/purge.rs\nDA:11,1\nDA:12,0\nDA:40,0\nDA:41,0\n",
        "SF:/w/srs/src/lib.rs\nDA:3,0\n",
        "SF:/w/srs/src/all_run.rs\nDA:1,1\n",
        "SF:/w/srs/src/main.rs\nDA:1,0\n",
        "SF:/w/gate/src/lib.rs\nDA:1,0\n",
        "SF:/elsewhere/x.rs\nDA:1,0\n",
    ))
    .unwrap();

    assert_eq!(
        missed_lines(&plan(), "srs", &unit),
        "  srs/src/lib.rs: 3\n  srs/src/purge.rs: 12, 40-41\n"
    );
}

#[test]
fn missed_lines_name_a_file_outside_the_workspace_root_in_full() {
    let plan = Plan {
        root: "/elsewhere".into(),
        ..plan()
    };
    let unit = parse("SF:/w/srs/src/lib.rs\nDA:3,0\n").unwrap();

    assert_eq!(
        missed_lines(&plan, "srs", &unit),
        "  /w/srs/src/lib.rs: 3\n"
    );
}

#[test]
fn line_ranges_join_the_consecutive_lines_that_never_ran() {
    let of = |hits: &[(u32, u64)]| line_ranges(&hits.iter().copied().collect());

    assert_eq!(
        of(&[(12, 0), (13, 4), (40, 0), (41, 0), (42, 0), (44, 0)]),
        "12, 40-42, 44"
    );
    assert_eq!(of(&[(1, 0), (2, 0)]), "1-2");
    assert_eq!(of(&[(1, 1)]), "");
}

#[test]
fn shortfall_says_how_far_a_crate_is_below_a_floor() {
    let at = |floor| shortfall("srs", "the unit test layer", floor, 1, 2);

    assert_eq!(
        at(Some(99.5)).as_deref(),
        Some("coverage: srs is at 50.0% of its lines (1/2) in the unit test layer, want 99.5%")
    );
    assert_eq!(at(Some(50.0)), None, "the floor itself is enough");
    assert_eq!(at(None), None, "a floor left out is not enforced");
}

#[test]
fn layer_shortfall_holds_a_crate_to_one_layer_s_floor() {
    let srs = &rows()[1];

    assert_eq!(
        layer_shortfall(&plan(), srs, TestLayer::Unit, "some tests").as_deref(),
        Some("coverage: srs is at 66.7% of its lines (2/3) in some tests, want 90%")
    );
    assert_eq!(
        layer_shortfall(&plan(), srs, TestLayer::Integration, "some tests"),
        None,
        "no floor is set for the layer, and another one's is not held"
    );
    let gate = Row {
        name: "gate".into(),
        ..srs.clone()
    };
    assert_eq!(
        layer_shortfall(&plan(), &gate, TestLayer::Unit, "some tests"),
        None,
        "the crate's own floor of 50 wins over the default 90"
    );
}

#[test]
fn unit_shortfall_names_a_crate_s_own_unit_tests_and_why_ci_may_differ() {
    let row = |name: &str| Row {
        name: name.into(),
        ..rows()[1].clone()
    };

    assert_eq!(
        unit_shortfall(&plan(), &row("srs")).as_deref(),
        Some(
            "coverage: srs is at 66.7% of its lines (2/3) in its own unit tests, want 90%; \
             CI also counts the lines another crate's unit tests run"
        )
    );
    assert_eq!(
        unit_shortfall(&plan(), &row("gate")),
        None,
        "2 of 3 lines meet a floor of 50"
    );
}
