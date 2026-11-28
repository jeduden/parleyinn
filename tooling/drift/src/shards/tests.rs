use std::collections::BTreeSet;

use super::*;
use crate::{cargo_test, cases, clippy, mdsmith};

fn names(spec: Option<&str>) -> Result<Vec<&'static str>, String> {
    shard(cases(), spec).map(|c| c.into_iter().map(|c| c.name).collect())
}

/// `n` checks of the light test target `package`.
fn light(package: &str, n: usize) -> Vec<Check> {
    vec![cargo_test(package, "t", "x"); n]
}

fn plan_of(checks: &[Check], n: usize) -> Vec<usize> {
    plan(&checks.iter().collect::<Vec<_>>(), n)
}

/// A case's weight in the tests that work the packing by hand.
const HEAVY: usize = 3;

#[test]
fn shard_holds_every_case_or_refuses_a_spec_that_is_not_i_of_n() {
    let all = names(None).unwrap();

    assert_eq!(names(Some("0/1")).unwrap(), all);
    for bad in ["3/3", "x/2", "1", "1/0"] {
        assert_eq!(
            names(Some(bad)).unwrap_err(),
            format!("shard {bad:?} is not i/n with i below n")
        );
    }
}

#[test]
fn every_case_lands_in_one_shard_in_its_registered_order() {
    let all = names(None).unwrap();

    for n in [2, 3, 24, 31] {
        let mut seen = Vec::new();
        for i in 0..n {
            let held = names(Some(&format!("{i}/{n}"))).unwrap();
            let at: Vec<usize> = held
                .iter()
                .map(|name| all.iter().position(|a| a == name).unwrap())
                .collect();
            assert!(at.is_sorted(), "shard {i}/{n} reorders its cases");
            assert!(!held.is_empty(), "shard {i}/{n} holds no case");
            seen.extend(held);
        }
        seen.sort_unstable();
        let mut want = all.clone();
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
fn a_case_of_a_slow_target_weighs_the_seconds_it_took_on_ci_and_any_other_one() {
    let checks = [
        scenario("ENG-18"),
        cargo_lib_test("engineering", "x"),
        cargo_lib_test("testkit", "x"),
        cargo_test("engineering", "checkout", "x"),
        cargo_test("engineering", "static_analysis", "x"),
        mdsmith(),
        cargo_lib_test("review-run", "x"),
        cargo_lib_test("review-eval", "x"),
    ];

    let groups = groups(&checks.iter().collect::<Vec<_>>());

    let weights: Vec<(usize, Vec<usize>)> =
        groups.into_iter().map(|g| (g.weight, g.cases)).collect();
    assert_eq!(
        weights,
        [
            (10, vec![0]),
            (11, vec![1]),
            (6, vec![6]),
            (4, vec![7]),
            (3, vec![4]),
            (1, vec![3]),
            (1, vec![2]),
            (1, vec![5]),
        ]
    );
}

#[test]
fn groups_come_heaviest_first_then_by_target_each_with_its_cases_in_order() {
    let cases_of = |checks: Vec<Check>| -> Vec<Vec<usize>> {
        groups(&checks.iter().collect::<Vec<_>>())
            .into_iter()
            .map(|g| g.cases)
            .collect()
    };
    let mut heavier_b = light("b", 2);
    heavier_b.extend(light("a", 3));
    heavier_b.extend([cargo_test("b", "t", "y"), cargo_test("b", "t", "z")]);
    let mut tied = light("b", 1);
    tied.extend(light("a", 1));

    assert_eq!(cases_of(heavier_b), [vec![0, 1, 5, 6], vec![2, 3, 4]]);
    assert_eq!(cases_of(tied), [vec![1], vec![0]]);
}

#[test]
fn a_slow_target_gets_shards_of_its_own_its_cases_dealt_over_them_in_turn() {
    let mut checks = vec![scenario("ENG-18"); 12];
    checks.extend(light("a", 20));

    let at = plan_of(&checks, 3);

    let mut want = vec![0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1];
    want.extend([2; 20]);
    assert_eq!(at, want);
}

#[test]
fn the_scenarios_come_first_so_shard_0_runs_some() {
    let mut checks = light("a", 20);
    checks.extend(vec![scenario("ENG-18"); 2]);

    let at = plan_of(&checks, 3);

    let mut want = vec![1; 20];
    want.extend([0, 2]);
    assert_eq!(at, want);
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
    let mut checks = light("a", 3);
    checks.extend(light("b", 2));
    checks.extend(light("c", 2));

    let at = plan_of(&checks, 2);

    assert_eq!(at, [0, 0, 0, 1, 1, 1, 1]);
}

#[test]
fn a_spare_shard_takes_half_the_heaviest() {
    let mut checks = light("a", 10);
    checks.extend(light("b", 10));

    let at = plan_of(&checks, 3);

    assert_eq!(
        at,
        [0, 2, 0, 2, 0, 2, 0, 2, 0, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]
    );
}

#[test]
fn fewer_cases_than_shards_leave_the_last_shards_empty() {
    assert_eq!(plan_of(&light("a", 2), 4), [0, 1]);
    assert_eq!(plan_of(&[], 4), Vec::<usize>::new());
}

#[test]
fn least_packing_raises_the_load_until_the_groups_fill_n_shards() {
    let groups = [
        Group {
            weight: HEAVY,
            cases: (0..12).collect(),
        },
        Group {
            weight: 1,
            cases: (12..16).collect(),
        },
    ];

    let loads: Vec<usize> = least_packing(&groups, 3)
        .into_iter()
        .map(|b| b.load)
        .collect();
    let whole: Vec<usize> = least_packing(&groups, 1)
        .into_iter()
        .map(|b| b.load)
        .collect();

    assert_eq!(loads, [21, 21, 7]);
    assert_eq!(whole, [46]);
}

#[test]
fn cost_weighs_each_case_and_each_target_once() {
    let groups = [
        Group {
            weight: HEAVY,
            cases: vec![0, 2],
        },
        Group {
            weight: 1,
            cases: vec![1],
        },
    ];

    let cost = cost(&groups, 3);

    assert_eq!(cost(&[0, 1, 2]), HEAVY * 2 + 1 + BUILD * 2);
    assert_eq!(cost(&[2]), HEAVY + BUILD);
    assert_eq!(cost(&[]), 0);
}

#[test]
fn pack_splits_a_group_too_heavy_for_one_shard_and_fits_the_rest_where_lightest() {
    let groups = [
        Group {
            weight: HEAVY,
            cases: (0..4).collect(),
        },
        Group {
            weight: 1,
            cases: vec![4],
        },
        Group {
            weight: 1,
            cases: vec![5],
        },
    ];

    let bins: Vec<(usize, Vec<usize>)> = pack(&groups, 10)
        .into_iter()
        .map(|b| (b.load, b.cases))
        .collect();

    assert_eq!(bins, [(9, vec![0, 2]), (9, vec![1, 3]), (8, vec![4, 5])]);
}

#[test]
fn deal_hands_out_the_cases_in_turn() {
    assert_eq!(deal(&[5, 6, 7, 8, 9], 2), [vec![5, 7, 9], vec![6, 8]]);
    assert_eq!(deal(&[5, 6], 3), [vec![5], vec![6], vec![]]);
}

#[test]
fn spread_splits_the_first_heaviest_shard_of_two_cases_or_more() {
    let bins = vec![
        Bin {
            load: 4,
            cases: vec![0],
        },
        Bin {
            load: 7,
            cases: vec![1, 2, 3, 4],
        },
        Bin {
            load: 7,
            cases: vec![5, 6, 7, 8],
        },
    ];

    let spread: Vec<Vec<usize>> = spread(bins, 4, |cases| cases.len())
        .into_iter()
        .map(|b| b.cases)
        .collect();

    assert_eq!(spread, [vec![0], vec![1, 3], vec![5, 6, 7, 8], vec![2, 4]]);
}
