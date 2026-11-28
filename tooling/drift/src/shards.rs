//! How CI's drift jobs divide the cases between them. A shard first
//! builds every target its checks run, and a fresh checkout leaves the
//! workspace's crates to compile again in every shard, so a shard holds
//! the cases of few targets. Its cases are weighed by how long they
//! take on CI's runners, so the shards end at about the same time.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::{Case, Check, cargo_lib_test, cargo_test, scenario};

/// What a shard spends on each target it builds, in the seconds a case
/// weighs: the first of its checks to run the target compiles it. A
/// small target's build takes about that; the largest take longer, but
/// each has shards of its own, and every one of them pays it alike.
const BUILD: usize = 3;

/// What a case of each slow target weighs: about the seconds such a
/// case took on CI's runners, where a case of any other target took
/// about one and weighs one. An injected source rebuilds the crates
/// between it and the test, and these tests sit on the largest crates;
/// a scenario also starts the scenarios' world. Fitted to the 24 shards
/// of one run, over the 420 cases registered when this was set: 9.5 s
/// for a scenario, 10.8 s for an engineering unit test, 6.0 s and 3.6 s
/// for one of review-run's and of review-eval's, 2.7 s for the static
/// analysis, and 1.1 s for any other.
fn slow() -> [(String, usize); 5] {
    [
        (target(&scenario("")), 10),
        (target(&cargo_lib_test("engineering", "")), 11),
        (target(&cargo_lib_test("review-run", "")), 6),
        (target(&cargo_lib_test("review-eval", "")), 4),
        (target(&cargo_test("engineering", "static_analysis", "")), 3),
    ]
}

/// The cases shard `spec`, of the form `i/n`, holds, in the order they
/// are registered; `None` holds them all. The `n` shards together hold
/// every case once. A target whose cases outweigh what one shard can
/// take gets shards of its own, its cases dealt over them in turn; the
/// lighter targets go whole into the lightest shard with room. Shard 0
/// runs scenarios: their runner needs nearly every dependency, so the
/// build shard 0 leaves, which CI keeps for every shard, serves them all.
///
/// # Errors
///
/// Fails when `spec` is not `i/n` with `i` below `n`.
pub fn shard(cases: Vec<Case>, spec: Option<&str>) -> Result<Vec<Case>, String> {
    let Some(spec) = spec else {
        return Ok(cases);
    };
    let (i, n) = parse(spec).ok_or_else(|| format!("shard {spec:?} is not i/n with i below n"))?;
    let at = plan(&cases.iter().map(|c| &c.check).collect::<Vec<_>>(), n);
    Ok(cases
        .into_iter()
        .zip(at)
        .filter(|(_, shard)| *shard == i)
        .map(|(c, _)| c)
        .collect())
}

/// The `i` and `n` of `spec`, when it is `i/n` with `i` below `n`.
fn parse(spec: &str) -> Option<(usize, usize)> {
    let (i, n) = spec.split_once('/')?;
    let (i, n) = (i.parse().ok()?, n.parse().ok()?);
    (i < n).then_some((i, n))
}

/// The target `check` builds and runs: its command up to the arguments
/// it passes on after `--`, so every check of one test target shares it.
fn target(check: &Check) -> String {
    let command: Vec<&str> = std::iter::once(check.tool.as_str())
        .chain(check.args.iter().map(String::as_str))
        .take_while(|arg| *arg != "--")
        .collect();
    command.join(" ")
}

/// The cases of one target, by their place in the registry, and the
/// weight of each.
struct Group {
    weight: usize,
    cases: Vec<usize>,
}

/// The checks grouped by the target each builds, each group's cases in
/// their order. The scenarios' group comes first, so shard 0 runs some;
/// the rest follow heaviest first, ties in the targets' order.
fn groups(checks: &[&Check]) -> Vec<Group> {
    let scenarios = target(&scenario(""));
    let slow = slow();
    let mut by_target: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, check) in checks.iter().enumerate() {
        by_target.entry(target(check)).or_default().push(at);
    }
    let mut groups: Vec<(bool, Group)> = by_target
        .into_iter()
        .map(|(target, cases)| {
            let weight = slow
                .iter()
                .find(|(slow, _)| *slow == target)
                .map_or(1, |(_, weight)| *weight);
            (target != scenarios, Group { weight, cases })
        })
        .collect();
    groups.sort_by_key(|(later, g)| (*later, Reverse(g.weight * g.cases.len())));
    groups.into_iter().map(|(_, g)| g).collect()
}

/// One shard's cases and their load: each case's weight, and [`BUILD`]
/// for each target among them.
struct Bin {
    load: usize,
    cases: Vec<usize>,
}

/// The shard of each check, by its place in `checks`: the least load
/// whose packing fills at most `n` shards, the spare shards then taking
/// half of the heaviest. `n` is at least one.
fn plan(checks: &[&Check], n: usize) -> Vec<usize> {
    let groups = groups(checks);
    let bins = spread(least_packing(&groups, n), n, cost(&groups, checks.len()));
    let mut at = vec![0; checks.len()];
    for (shard, bin) in bins.into_iter().enumerate() {
        for case in bin.cases {
            at[case] = shard;
        }
    }
    at
}

/// The packing of the least load that fills at most `n` shards.
fn least_packing(groups: &[Group], n: usize) -> Vec<Bin> {
    let total: usize = groups.iter().map(|g| g.weight * g.cases.len()).sum();
    let heaviest = groups.iter().map(|g| g.weight).max().unwrap_or(1);
    let mut load = (BUILD + total).div_ceil(n).max(BUILD + heaviest);
    loop {
        let bins = pack(groups, load);
        if bins.len() <= n {
            return bins;
        }
        load += 1;
    }
}

/// Weighs a shard's cases, given by their places among `cases` checks:
/// each case's weight, and [`BUILD`] for each target among them.
fn cost(groups: &[Group], cases: usize) -> impl Fn(&[usize]) -> usize {
    let mut of = vec![(0, 0); cases];
    for (group, g) in groups.iter().enumerate() {
        for &case in &g.cases {
            of[case] = (group, g.weight);
        }
    }
    move |held: &[usize]| {
        let targets: BTreeSet<usize> = held.iter().map(|&case| of[case].0).collect();
        held.iter().map(|&case| of[case].1).sum::<usize>() + BUILD * targets.len()
    }
}

/// The groups packed into shards of at most `load` each, `load` at
/// least [`BUILD`] and the heaviest case together. A group too heavy for
/// one shard is dealt over as few shards of its own as hold it; any
/// other goes whole into the lightest shard it fits, or a new one.
fn pack(groups: &[Group], load: usize) -> Vec<Bin> {
    let mut bins: Vec<Bin> = Vec::new();
    for g in groups {
        let whole = BUILD + g.weight * g.cases.len();
        if whole > load {
            let each = (load - BUILD) / g.weight;
            let parts = deal(&g.cases, g.cases.len().div_ceil(each));
            bins.extend(parts.into_iter().map(|cases| Bin {
                load: BUILD + g.weight * cases.len(),
                cases,
            }));
        } else if let Some(bin) = bins
            .iter_mut()
            .filter(|b| b.load + whole <= load)
            .min_by_key(|b| b.load)
        {
            bin.load += whole;
            bin.cases.extend(&g.cases);
        } else {
            bins.push(Bin {
                load: whole,
                cases: g.cases.clone(),
            });
        }
    }
    bins
}

/// `cases` dealt in turn into `parts` lists.
fn deal(cases: &[usize], parts: usize) -> Vec<Vec<usize>> {
    (0..parts)
        .map(|part| cases.iter().skip(part).step_by(parts).copied().collect())
        .collect()
}

/// `bins` with the first heaviest shard of two cases or more dealt into
/// two, its second half a new shard, until there are `n` or no shard
/// holds two; `cost` weighs a half.
fn spread(mut bins: Vec<Bin>, n: usize, cost: impl Fn(&[usize]) -> usize) -> Vec<Bin> {
    while bins.len() < n {
        let Some(at) = (0..bins.len())
            .filter(|&b| bins[b].cases.len() > 1)
            .min_by_key(|&b| Reverse(bins[b].load))
        else {
            break;
        };
        let halves = deal(&bins[at].cases, 2);
        for (half, cases) in halves.into_iter().enumerate() {
            let bin = Bin {
                load: cost(&cases),
                cases,
            };
            if half == 0 {
                bins[at] = bin;
            } else {
                bins.push(bin);
            }
        }
    }
    bins
}

#[cfg(test)]
mod tests;
