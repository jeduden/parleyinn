//! How CI's drift jobs divide the cases between them. A shard first
//! builds every target its checks run, and a fresh checkout leaves the
//! workspace's crates to compile again in every shard, so a shard holds
//! the cases of few targets. A case weighs the seconds it takes on CI's
//! runners, and one that edits a source cargo compiles takes far more:
//! cargo rebuilds the edited crate and every crate built on it, and
//! again for the next case, from the restored source. A shard runs
//! those cases last, so one rebuild serves both a case's edit and the
//! restore of the case before it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::{Case, Check, cargo_lib_test, scenario};

/// What the checks of one target cost a shard, in whole seconds on CI's
/// runners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cost {
    /// Once, for the first of the shard's checks to run the target.
    build: usize,
    /// Each time a check runs: on the unedited copy, and on its case.
    run: usize,
    /// For a case that edits a source the target is compiled from.
    rebuild: usize,
}

/// What a target [`slow`] does not name costs.
const LIGHT: Cost = Cost {
    build: 3,
    run: 1,
    rebuild: 1,
};

/// The targets that cost more than [`LIGHT`], fitted to the step times
/// of one CI run over the 420 cases registered when this was set: the
/// scenarios' runner took 28 s to build, a scenario about 2 s to run,
/// and 21 s more when its case edits a compiled source; an engineering
/// unit test 15 s, under 1 s and 11 s; one of review-run's 9 s, under
/// 1 s and 4 s; one of review-eval's 3 s, under 1 s and 3 s. Any other
/// target took about 3 s to build and under 1 s for the rest.
fn slow() -> [(String, Cost); 4] {
    let cost = |build, run, rebuild| Cost {
        build,
        run,
        rebuild,
    };
    [
        (target(&scenario("")), cost(28, 2, 21)),
        (target(&cargo_lib_test("engineering", "")), cost(15, 1, 11)),
        (target(&cargo_lib_test("review-run", "")), cost(9, 1, 4)),
        (target(&cargo_lib_test("review-eval", "")), cost(3, 1, 3)),
    ]
}

/// What the checks of `target` cost.
fn cost_of(target: &str) -> Cost {
    slow()
        .into_iter()
        .find(|(slow, _)| slow == target)
        .map_or(LIGHT, |(_, cost)| cost)
}

/// Whether `path`, the file a case changes, is a source cargo compiles:
/// Rust, a file under a crate's `src`, which its code may include, or
/// the workspace's manifest or cargo configuration, which can change
/// how every crate builds.
fn compiled(path: &str) -> bool {
    path.ends_with(".rs")
        || path.contains("/src/")
        || path == "Cargo.toml"
        || path == ".cargo/config.toml"
}

/// What a case of `check` that changes `path` costs a shard besides its
/// target's build: its check's two runs, and the rebuild its edit
/// causes when `path` is a compiled source.
fn weight(check: &Check, path: &str) -> usize {
    let cost = cost_of(&target(check));
    2 * cost.run + if compiled(path) { cost.rebuild } else { 0 }
}

/// How many shards CI gives a full run.
pub const SHARDS: usize = 24;

/// How many shards the `selected` cases of the registry `all` need: the
/// full run's [`SHARDS`] in proportion to their weight, the builds of
/// their targets with them, at least one and no more than one a case.
#[must_use]
pub fn shard_count(selected: &[Case], all: &[Case]) -> usize {
    (SHARDS * load(selected))
        .div_ceil(load(all).max(1))
        .clamp(1, SHARDS)
        .min(selected.len().max(1))
}

/// What `cases` cost one shard that held them all: each case's weight,
/// and once the build of each target among them.
fn load(cases: &[Case]) -> usize {
    let builds: BTreeMap<String, usize> = cases
        .iter()
        .map(|c| {
            let target = target(&c.check);
            let build = cost_of(&target).build;
            (target, build)
        })
        .collect();
    let weights = cases.iter().map(|c| weight(&c.check, c.injection.edited()));
    weights.sum::<usize>() + builds.values().sum::<usize>()
}

/// The cases shard `spec`, of the form `i/n`, holds, in the order it
/// runs them; `None` holds them all, in the order one shard would run
/// them. The `n` shards together hold every case once. A target whose
/// cases outweigh what one shard can take gets shards of its own, its
/// cases dealt over them heaviest first; the lighter targets go whole
/// into the lightest shard with room. Shard 0 runs scenarios: their
/// runner needs nearly every dependency, so the build shard 0 leaves,
/// which CI keeps for every shard, serves them all. A shard runs the
/// cases that edit no compiled source first, then the others, each
/// target's cases together, in the order they are registered.
///
/// # Errors
///
/// Fails when `spec` is not `i/n` with `i` below `n`.
pub fn shard(cases: Vec<Case>, spec: Option<&str>) -> Result<Vec<Case>, String> {
    let (i, n) = match spec {
        None => (0, 1),
        Some(spec) => {
            parse(spec).ok_or_else(|| format!("shard {spec:?} is not i/n with i below n"))?
        }
    };
    let edits: Vec<(&Check, &str)> = cases
        .iter()
        .map(|c| (&c.check, c.injection.edited()))
        .collect();
    let held = plan(&edits, n).into_iter().nth(i).unwrap_or_default();
    let mut place = vec![None; cases.len()];
    for (at, &case) in held.iter().enumerate() {
        place[case] = Some(at);
    }
    let mut picked: Vec<(usize, Case)> = cases
        .into_iter()
        .zip(place)
        .filter_map(|(c, at)| at.map(|at| (at, c)))
        .collect();
    picked.sort_by_key(|(at, _)| *at);
    Ok(picked.into_iter().map(|(_, c)| c).collect())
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

/// The cases of one target, by their place in the registry, and what
/// building the target costs.
struct Group {
    build: usize,
    cases: Vec<usize>,
}

/// The cases, each a check and the file its injection changes, grouped
/// by the target each check builds, each group's cases in their order.
/// The scenarios' group comes first, so shard 0 runs some; the rest
/// follow heaviest first by the `weights` of their cases, ties in the
/// targets' order.
fn groups(cases: &[(&Check, &str)], weights: &[usize]) -> Vec<Group> {
    let scenarios = target(&scenario(""));
    let mut by_target: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, (check, _)) in cases.iter().enumerate() {
        by_target.entry(target(check)).or_default().push(at);
    }
    let mut groups: Vec<(bool, usize, Group)> = by_target
        .into_iter()
        .map(|(target, cases)| {
            let weight = cases.iter().map(|&case| weights[case]).sum();
            let build = cost_of(&target).build;
            (target != scenarios, weight, Group { build, cases })
        })
        .collect();
    groups.sort_by_key(|(later, weight, _)| (*later, Reverse(*weight)));
    groups.into_iter().map(|(_, _, g)| g).collect()
}

/// One shard's cases and their load.
struct Bin {
    load: usize,
    cases: Vec<usize>,
}

/// The cases each shard holds, by their place in `cases`, each case a
/// check and the file its injection changes, in the order the shard
/// runs them: the least load whose packing fills at most `n` shards,
/// the spare shards then taking half of the heaviest. `n` is at least
/// one.
fn plan(cases: &[(&Check, &str)], n: usize) -> Vec<Vec<usize>> {
    let weights: Vec<usize> = cases
        .iter()
        .map(|(check, path)| weight(check, path))
        .collect();
    let groups = groups(cases, &weights);
    let cost = cost(&groups, &weights, cases.len());
    let bins = spread(least_packing(&groups, &weights, n), n, &weights, cost);
    let mut rank = vec![0; cases.len()];
    for (group, g) in groups.iter().enumerate() {
        for &case in &g.cases {
            rank[case] = group;
        }
    }
    bins.into_iter()
        .map(|bin| {
            let mut held = bin.cases;
            held.sort_by_key(|&case| (compiled(cases[case].1), rank[case], case));
            held
        })
        .collect()
}

/// The packing of the least load that fills at most `n` shards.
fn least_packing(groups: &[Group], weights: &[usize], n: usize) -> Vec<Bin> {
    let heaviest_case = |g: &Group| g.cases.iter().map(|&case| weights[case]).max();
    let total: usize = groups.iter().map(|g| whole(g, weights)).sum();
    let heaviest = groups
        .iter()
        .map(|g| g.build + heaviest_case(g).unwrap_or(0))
        .max()
        .unwrap_or(0);
    let mut load = total.div_ceil(n).max(heaviest);
    loop {
        let bins = pack(groups, weights, load);
        if bins.len() <= n {
            return bins;
        }
        load += 1;
    }
}

/// What a group costs one shard that holds it whole.
fn whole(group: &Group, weights: &[usize]) -> usize {
    group.build + group.cases.iter().map(|&case| weights[case]).sum::<usize>()
}

/// Weighs a shard's cases, given by their places among `cases` cases:
/// each case's weight, and once the build of each target among them.
fn cost<'a>(
    groups: &'a [Group],
    weights: &'a [usize],
    cases: usize,
) -> impl Fn(&[usize]) -> usize + 'a {
    let mut of = vec![(0, 0); cases];
    for (group, g) in groups.iter().enumerate() {
        for &case in &g.cases {
            of[case] = (group, g.build);
        }
    }
    move |held: &[usize]| {
        let builds: BTreeMap<usize, usize> = held.iter().map(|&case| of[case]).collect();
        held.iter().map(|&case| weights[case]).sum::<usize>() + builds.values().sum::<usize>()
    }
}

/// The groups packed into shards of at most `load` each, `load` at
/// least any group's build and its heaviest case together. A group too
/// heavy for one shard is split over shards of its own; any other goes
/// whole into the lightest shard it fits, or a new one.
fn pack(groups: &[Group], weights: &[usize], load: usize) -> Vec<Bin> {
    let mut bins: Vec<Bin> = Vec::new();
    for g in groups {
        let whole = whole(g, weights);
        if whole > load {
            bins.extend(split(g, weights, load));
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

/// `group` dealt over the fewest shards of its own that each hold at
/// most `load`, `load` at least its build and its heaviest case
/// together.
fn split(group: &Group, weights: &[usize], load: usize) -> Vec<Bin> {
    let room = load - group.build;
    let mut parts = (whole(group, weights) - group.build).div_ceil(room);
    loop {
        let bins = deal(&group.cases, weights, parts);
        if bins.iter().all(|b| b.load <= room) {
            return bins
                .into_iter()
                .map(|b| Bin {
                    load: group.build + b.load,
                    cases: b.cases,
                })
                .collect();
        }
        parts += 1;
    }
}

/// `cases` dealt into `parts` shards, heaviest first, each case to the
/// lightest shard so far, ties to the first: each shard's load is the
/// `weights` of its cases, which it holds in their order.
fn deal(cases: &[usize], weights: &[usize], parts: usize) -> Vec<Bin> {
    let mut heaviest_first = cases.to_vec();
    heaviest_first.sort_by_key(|&case| (Reverse(weights[case]), case));
    let mut bins: Vec<Bin> = (0..parts)
        .map(|_| Bin {
            load: 0,
            cases: Vec::new(),
        })
        .collect();
    for case in heaviest_first {
        if let Some(bin) = bins.iter_mut().min_by_key(|b| b.load) {
            bin.load += weights[case];
            bin.cases.push(case);
        }
    }
    for bin in &mut bins {
        bin.cases.sort_unstable();
    }
    bins
}

/// `bins` with the first heaviest shard of two cases or more dealt into
/// two by the `weights` of its cases, its second half a new shard,
/// until there are `n` or no shard holds two; `cost` weighs a half.
fn spread(
    mut bins: Vec<Bin>,
    n: usize,
    weights: &[usize],
    cost: impl Fn(&[usize]) -> usize,
) -> Vec<Bin> {
    while bins.len() < n {
        let Some(at) = (0..bins.len())
            .filter(|&b| bins[b].cases.len() > 1)
            .min_by_key(|&b| Reverse(bins[b].load))
        else {
            break;
        };
        let halves = deal(&bins[at].cases, weights, 2);
        for (half, b) in halves.into_iter().enumerate() {
            let bin = Bin {
                load: cost(&b.cases),
                cases: b.cases,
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
