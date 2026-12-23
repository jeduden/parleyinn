use std::collections::BTreeSet;

use super::*;
use crate::{cargo_test, cases, clippy, mdsmith};

fn names(spec: Option<&str>) -> Result<Vec<&'static str>, String> {
    shard(cases(), spec).map(|c| c.into_iter().map(|c| c.name).collect())
}

fn registered() -> Vec<&'static str> {
    cases().into_iter().map(|c| c.name).collect()
}

/// A case of `check` whose injection changes a document.
fn plain(check: Check) -> (Check, &'static str) {
    (check, "docs/a.md")
}

/// A case of `check` whose injection changes a Rust source.
fn rust(check: Check) -> (Check, &'static str) {
    (check, "tooling/a/src/lib.rs")
}

/// `n` cases of the light test target `package` that change a document.
fn light(package: &str, n: usize) -> Vec<(Check, &'static str)> {
    vec![plain(cargo_test(package, "t", "x")); n]
}

fn edits<'a>(drifts: &'a [(Check, &'static str)]) -> Vec<(&'a Check, &'static str)> {
    drifts.iter().map(|(check, path)| (check, *path)).collect()
}

fn plan_of(drifts: &[(Check, &'static str)], n: usize) -> Vec<Vec<usize>> {
    plan(&edits(drifts), n)
}

/// Each group's build and cases.
fn groups_of(drifts: &[(Check, &'static str)]) -> Vec<(usize, Vec<usize>)> {
    let edits = edits(drifts);
    let weights: Vec<usize> = edits.iter().map(|(c, path)| weight(c, path)).collect();
    groups(&edits, &weights)
        .into_iter()
        .map(|g| (g.build, g.cases))
        .collect()
}

fn loads(bins: Vec<Bin>) -> Vec<(usize, Vec<usize>)> {
    bins.into_iter().map(|b| (b.load, b.cases)).collect()
}

#[test]
fn shard_holds_every_case_or_refuses_a_spec_that_is_not_i_of_n() {
    let all = names(None).unwrap();
    let mut held = all.clone();
    held.sort_unstable();
    let mut want = registered();
    want.sort_unstable();

    assert_eq!(held, want);
    assert_eq!(names(Some("0/1")).unwrap(), all);
    for bad in ["3/3", "x/2", "1", "1/0"] {
        assert_eq!(
            names(Some(bad)).unwrap_err(),
            format!("shard {bad:?} is not i/n with i below n")
        );
    }
}

/// A shard runs the cases that edit no compiled source first, then the
/// others; within each, a target's cases run together, in the order
/// they are registered.
#[test]
fn every_case_lands_in_one_shard_which_runs_its_rebuilds_last() {
    let registered = registered();

    for n in [2, 3, 24, 31] {
        let mut seen = Vec::new();
        for i in 0..n {
            let held = shard(cases(), Some(&format!("{i}/{n}"))).unwrap();
            assert!(!held.is_empty(), "shard {i}/{n} holds no case");
            let mut runs: Vec<(bool, String)> = Vec::new();
            let mut last = 0;
            for c in &held {
                let at = registered.iter().position(|r| *r == c.name).unwrap();
                let run = (compiled(c.injection.edited()), target(&c.check));
                if runs.last() == Some(&run) {
                    assert!(last < at, "shard {i}/{n} reorders {run:?}");
                } else {
                    assert!(!runs.contains(&run), "shard {i}/{n} splits {run:?}");
                    runs.push(run);
                }
                last = at;
            }
            assert!(
                runs.iter().map(|(rebuilds, _)| rebuilds).is_sorted(),
                "shard {i}/{n} runs a case that rebuilds before one that does not"
            );
            seen.extend(held.into_iter().map(|c| c.name));
        }
        seen.sort_unstable();
        let mut want = registered.clone();
        want.sort_unstable();
        assert_eq!(seen, want, "{n} shards");
    }
}

/// Round robin built nearly every target in every shard: 226 builds of
/// 31 targets over 24 shards. A target in shards of its own, or whole in
/// one shard, is built once per shard that holds it.
#[test]
fn the_shards_build_few_targets_each() {
    let all = cases();
    let targets: BTreeSet<String> = all.iter().map(|c| target(&c.check)).collect();
    let n = 24;

    let built: usize = (0..n)
        .map(|i| {
            let held = shard(cases(), Some(&format!("{i}/{n}"))).unwrap();
            held.iter()
                .map(|c| target(&c.check))
                .collect::<BTreeSet<_>>()
                .len()
        })
        .sum();

    assert!(
        built <= targets.len() + n,
        "{n} shards build {built} targets, of {} distinct",
        targets.len()
    );
}

#[test]
fn a_check_builds_its_command_up_to_the_arguments_it_passes_on() {
    assert_eq!(
        target(&scenario("ENG-18")),
        "cargo test --locked -p scenario --test bdd"
    );
    assert_eq!(
        target(&cargo_lib_test("engineering", "x")),
        "cargo test --locked -p engineering --lib"
    );
    assert_eq!(target(&clippy("parinn")), "cargo clippy --locked -p parinn");
    assert_eq!(target(&mdsmith()), "mdsmith check .");
}

#[test]
fn a_case_weighs_its_two_runs_and_the_rebuild_a_compiled_edit_causes() {
    let (doc, src) = ("docs/a.md", "tooling/a/src/lib.rs");

    let weights = [
        weight(&scenario("ENG-18"), doc),
        weight(&scenario("ENG-18"), src),
        weight(&cargo_lib_test("engineering", "x"), doc),
        weight(&cargo_lib_test("engineering", "x"), src),
        weight(&cargo_lib_test("review-run", "x"), src),
        weight(&cargo_lib_test("review-eval", "x"), src),
        weight(&mdsmith(), doc),
        weight(&cargo_test("engineering", "checkout", "x"), src),
    ];

    assert_eq!(weights, [4, 25, 2, 13, 6, 5, 2, 3]);
    assert_eq!(cost_of(&target(&scenario(""))).build, 28);
    assert_eq!(cost_of(&target(&mdsmith())), LIGHT);
}

#[test]
fn a_compiled_source_is_rust_a_crate_s_src_or_the_workspace_s_build_setup() {
    for path in [
        "crates/parinn/src/lib.rs",
        "tooling/scenario/tests/bdd/x.rs",
        "build.rs",
        "tooling/engineering/src/license_texts/canon/MIT.txt",
        "Cargo.toml",
        ".cargo/config.toml",
    ] {
        assert!(compiled(path), "{path}");
    }
    for path in [
        "docs/srs/10-engineering-quality.md",
        ".github/workflows/ci.yml",
        "crates/parinn/Cargo.toml",
        "tooling/engineering/oversize.txt",
        "deny.toml",
    ] {
        assert!(!compiled(path), "{path}");
    }
}

#[test]
fn groups_come_scenarios_first_then_heaviest_first_each_with_its_cases_in_order() {
    let mut heavier_b = light("b", 2);
    heavier_b.extend(light("a", 3));
    heavier_b.extend([
        plain(cargo_test("b", "t", "y")),
        plain(cargo_test("b", "t", "z")),
    ]);
    let mut tied = light("b", 1);
    tied.extend(light("a", 1));
    let mut rebuilds_b = light("a", 2);
    rebuilds_b.extend(vec![rust(cargo_test("b", "t", "x")); 2]);
    let mut lighter_scenario = light("a", 3);
    lighter_scenario.push(plain(scenario("ENG-18")));

    assert_eq!(
        groups_of(&heavier_b),
        [(3, vec![0, 1, 5, 6]), (3, vec![2, 3, 4])]
    );
    assert_eq!(groups_of(&tied), [(3, vec![1]), (3, vec![0])]);
    assert_eq!(groups_of(&rebuilds_b), [(3, vec![2, 3]), (3, vec![0, 1])]);
    assert_eq!(
        groups_of(&lighter_scenario),
        [(28, vec![3]), (3, vec![0, 1, 2])]
    );
}

#[test]
fn a_slow_target_gets_shards_of_its_own_its_cases_dealt_heaviest_first() {
    let mut drifts = vec![rust(scenario("ENG-18")); 4];
    drifts.extend(vec![plain(scenario("ENG-18")); 4]);
    drifts.extend(light("a", 20));

    let plan = plan_of(&drifts, 3);

    assert_eq!(
        plan,
        [vec![4, 6, 0, 2], vec![5, 7, 1, 3], (8..28).collect()]
    );
}

#[test]
fn the_scenarios_come_first_so_shard_0_runs_some() {
    let mut drifts = light("a", 20);
    drifts.extend(vec![plain(scenario("ENG-18")); 2]);

    let plan = plan_of(&drifts, 3);

    let evens: Vec<usize> = (0..20).step_by(2).collect();
    let odds: Vec<usize> = (1..20).step_by(2).collect();
    assert_eq!(plan, [vec![20, 21], evens, odds]);
    let first = shard(cases(), Some("0/24")).unwrap();
    assert!(
        first
            .iter()
            .any(|c| target(&c.check) == target(&scenario(""))),
        "{:?}",
        first.iter().map(|c| c.name).collect::<Vec<_>>()
    );
}

#[test]
fn light_targets_share_a_shard_each_whole() {
    let mut drifts = light("a", 3);
    drifts.extend(light("b", 2));
    drifts.extend(light("c", 2));

    assert_eq!(plan_of(&drifts, 2), [vec![0, 1, 2], vec![3, 4, 5, 6]]);
}

#[test]
fn a_spare_shard_takes_half_the_heaviest() {
    let mut drifts = light("a", 10);
    drifts.extend(light("b", 10));

    assert_eq!(
        plan_of(&drifts, 3),
        [vec![0, 2, 4, 6, 8], (10..20).collect(), vec![1, 3, 5, 7, 9]]
    );
}

#[test]
fn a_shard_runs_the_cases_that_rebuild_last_each_target_s_together() {
    let drifts = [
        rust(cargo_test("a", "t", "x")),
        plain(cargo_test("a", "t", "x")),
        rust(cargo_test("b", "t", "x")),
        plain(cargo_test("b", "t", "x")),
    ];

    assert_eq!(plan_of(&drifts, 1), [vec![1, 3, 0, 2]]);
}

#[test]
fn fewer_cases_than_shards_fill_fewer_shards_and_leave_the_rest_empty() {
    assert_eq!(plan_of(&light("a", 2), 4), [vec![0], vec![1]]);
    assert_eq!(plan_of(&[], 4), Vec::<Vec<usize>>::new());
    let two = cases().into_iter().take(2).collect();
    assert_eq!(shard(two, Some("3/4")).unwrap(), Vec::new());
}

#[test]
fn least_packing_raises_the_load_until_the_groups_fill_n_shards() {
    let mut weights = vec![3; 12];
    weights.extend([1; 4]);
    let groups = [
        Group {
            build: 3,
            cases: (0..12).collect(),
        },
        Group {
            build: 3,
            cases: (12..16).collect(),
        },
    ];

    let loads = |n| -> Vec<usize> {
        least_packing(&groups, &weights, n)
            .into_iter()
            .map(|b| b.load)
            .collect()
    };

    assert_eq!(loads(3), [21, 21, 7]);
    assert_eq!(loads(1), [46]);
}

#[test]
fn cost_weighs_each_case_and_each_target_s_build_once() {
    let groups = [
        Group {
            build: 28,
            cases: vec![0, 2],
        },
        Group {
            build: 3,
            cases: vec![1],
        },
    ];

    let cost = cost(&groups, &[25, 2, 4], 3);

    assert_eq!(cost(&[0, 1, 2]), 25 + 2 + 4 + 28 + 3);
    assert_eq!(cost(&[2]), 4 + 28);
    assert_eq!(cost(&[]), 0);
}

#[test]
fn pack_splits_a_group_too_heavy_for_one_shard_and_fits_the_rest_where_lightest() {
    let one = |case| Group {
        build: 3,
        cases: vec![case],
    };
    let groups = [
        Group {
            build: 3,
            cases: (0..4).collect(),
        },
        one(4),
        one(5),
        one(6),
    ];

    let bins = loads(pack(&groups, &[3, 3, 3, 3, 3, 2, 1], 10));

    assert_eq!(
        bins,
        [
            (9, vec![0, 2]),
            (9, vec![1, 3]),
            (6, vec![4]),
            (9, vec![5, 6])
        ]
    );
}

#[test]
fn split_deals_over_more_shards_until_each_fits_the_load() {
    let group = Group {
        build: 3,
        cases: vec![0, 1, 2],
    };

    let bins = loads(split(&group, &[4, 4, 4], 10));

    assert_eq!(bins, [(7, vec![0]), (7, vec![1]), (7, vec![2])]);
}

#[test]
fn deal_hands_each_case_heaviest_first_to_the_lightest_shard() {
    let weights = [1, 3, 2, 2, 1, 1, 1];

    let two = loads(deal(&[0, 1, 2, 3, 4], &weights, 2));
    let three = loads(deal(&[5, 6], &weights, 3));

    assert_eq!(two, [(5, vec![0, 1, 4]), (4, vec![2, 3])]);
    assert_eq!(three, [(1, vec![5]), (1, vec![6]), (0, vec![])]);
}

#[test]
fn spread_splits_the_first_heaviest_shard_of_two_cases_or_more() {
    let bins = vec![
        Bin {
            load: 5,
            cases: vec![0, 1],
        },
        Bin {
            load: 7,
            cases: vec![2, 3, 4, 5],
        },
        Bin {
            load: 7,
            cases: vec![6, 7, 8, 9],
        },
    ];

    let spread = loads(spread(bins, 4, &[1; 10], |cases| cases.len()));

    assert_eq!(
        spread,
        [
            (5, vec![0, 1]),
            (2, vec![2, 4]),
            (7, vec![6, 7, 8, 9]),
            (2, vec![3, 5])
        ]
    );
}

#[test]
fn shard_count_is_the_full_run_s_share_of_the_selected_weight() {
    let all = cases();

    assert_eq!(shard_count(&all, &all), SHARDS);
    assert_eq!(shard_count(&[], &all), 1);
    assert_eq!(shard_count(&all[..1], &all), 1);
    let half = shard_count(&all[..all.len() / 2], &all);
    assert!(half > 1 && half < SHARDS, "{half}");
}

#[test]
fn shard_count_leaves_no_shard_without_a_case() {
    let all = cases();
    let scenarios: Vec<Case> = all
        .iter()
        .filter(|c| c.check.to_string().contains("-p scenario"))
        .take(3)
        .cloned()
        .collect();

    let n = shard_count(&scenarios, &scenarios);

    assert_eq!(n, scenarios.len());
    for i in 0..n {
        assert!(
            !shard(scenarios.clone(), Some(&format!("{i}/{n}")))
                .unwrap()
                .is_empty()
        );
    }
}
