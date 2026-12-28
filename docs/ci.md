---
summary: >-
  What ParleyInn asks of its CI: a fast build, a stable build that does
  not flake, and failure output that tells the author what to do, with
  the ci-engineer agent and ci-review skill that check it.
---
# CI expectations

How the pipelines run is in [development.md](development.md). This page
says what they must be. The `ci-engineer` agent reviews them against it,
and the `ci-review` skill measures them.

## Fast

- The `CI` job waits for every other job, so the slowest chain of jobs
  sets the wall clock. Keep that chain short.
- Jobs that can run side by side do. A job names only the jobs it needs.
- Every job restores a cache keyed on the pins, and installs tools once. A
  key that changes every run, or a cache nothing reads, is waste. The one
  exception is the release build, which takes no branch-writable cache;
  the cache holds only the tools, so the first release under the cap is
  the measurement that confirms the build fits without it.
- No job repeats another's build, download or install: the shards of the
  scenarios share one build, and those of their coverage another, handed over
  by `pack-build`. Work too slow for a pull request moves to the nightly job.
- Every job in `ci.yml` and `build.yml` sets `timeout-minutes: 5`. A job
  that cannot finish in five minutes fails, which is the signal to speed it
  up or split it, not raise the limit. Other workflows size theirs to work.
- A sharded job takes its shard from its place in the matrix
  (`strategy.job-index` of `strategy.job-total`), not from a number the
  matrix lists, so the shards cover the work once whatever the list says. The
  scenarios divide by a hash of the feature file and scenario name (`--shard
  K/N`, or `PARINN_BDD_SHARD` for `cargo test -p scenario`), the benchmark
  rounds by position, unit coverage (`coverage --layer unit --shard K/N`) by
  every Nth crate name. The `test` job's shards each run the crates of the
  package list at their position, and a gate test fails when a crate is in no
  list or in two.
- A push to main and a manual run inject every drift case. A pull
  request injects a case when it changes the file the case edits, the
  file that holds its check's own test, its scenario, a step the scenario
  matches or its script, or the case file that registers it (ENG-27).
  [sources.rs](../tooling/drift/src/select/sources.rs) finds those
  files, and a case for which it cannot find one of them always runs. Any other
  change under `tooling/drift/`, `.cargo/` or `.github/actions/`, or to
  a workspace manifest, lock or tool pin, `clippy.toml`, the gate list or
  `ci.yml`, selects every case. A change that weakens a check through
  any other file is caught by the push to main, after it has landed.
  The `drift-plan` job selects and sizes the matrix: the full run's 24
  shards in proportion to the selected cases' weight, at least one.
- The drift cases divide by the build target their check builds, so a
  shard compiles few targets. A case weighs the seconds it takes on
  CI's runners: its check's run on the unedited copy and on the case.
  A case that edits a source cargo compiles also weighs the rebuild
  that causes, about 21 s for a scenario, 11 s for an engineering unit
  test and 3 to 4 s for review-run's or review-eval's unit tests. A
  target too heavy for one shard gets shards of its own, its cases
  dealt over them heaviest first; a lighter one goes whole into the
  lightest shard with room. A shard runs the cases that edit no
  compiled source first, so one rebuild serves both a case's edit and
  the restore of the case before it. Shard 0 runs scenarios when the
  run has any, whose runner needs nearly every dependency, so shard 0
  of a run that injects every case saves the build every shard restores,
  once it passes. On a miss it builds from nothing, so the cache holds
  no older build, and none holds debug information: a slow runner spends
  the job unpacking a large cache. Every shard copies the checkout to
  one path, `DRIFT_WORK_DIR`: rustc reuses a cached incremental build
  only from the directory it was made in. The suite logs each step's
  time as it happens, so a slow shard shows which case ran long.
- The `CI` job records each job's duration and result in its job summary
  and uploads them as the `ci-timings` artifact. Read those; do not
  measure again.
- A review's timing and cost per agent run are in its `review-reports`
  artifact, the run report `report.html` and the run list `agent-runs.jsonl`;
  read those before timing a review again.

A later round of a pull request's review reads what changed (ENG-47).
Each review keeps `review/round.json`, its head and a diff digest of each
file's diff, beside its findings. When the last review left an open
blocking finding and its head is an ancestor, only the files whose diff
changed since are dispatched, each to its specialists with the open
findings on it to check again; the findings on the rest are carried,
marked `carried`, and the job summary names the mode and each file not
dispatched. An interdiff round that leaves nothing blocking is followed by
a full round of the head in the same run, and the gate approves from no
interdiff round. The decision lives in `review-run`; `review-previous.sh`
only fetches the record and asks git about the ancestry.

## Feedback time

The loop is edit, check here, review here, push, CI, fix. Each turn of it
is short, because a finding found late costs a whole round.

- Review here before every push: `scripts/review-local.sh` runs the
  review against `origin/main`, or with `--base REF` against the commit
  last reviewed, so a fix cycle reviews only what moved. A small change
  reviews in about a minute. The agents are the head's definitions, what
  main has after the merge; `--agents base` runs main's, as CI does.
  `--resume` reruns only what the last run left without an accepted
  report and each agent whose answer key changed, so a slip costs one run.
  `review-run --answers DIR` also reuses every stored answer whose key is
  unchanged; no workflow gives it a store yet.
  A review that aborts on a mass failure of its specialists says so
  apart from any finding: fix the outage or prompt, then `--resume`.
- The review reads the head merged into main, as landing it would leave
  main, here and in CI: a branch that merged main and another pull
  request apart, or one behind main, is reviewed and evaluated on its own
  change alone. A head that does not merge with main is not reviewed, and
  the review names the files that conflict: merge main into the branch.
- A pull request's reviews share one cost cap, ENG-38's, 5 USD counted over all
  of them: each review keeps what it spent in a `review-spend-pr-<N>` artifact,
  and the next looks that name up and sums every one into
  `review-run --spent-before` (ENG-37), up to 1000 of them, so reviews run side
  by side, cancelled or rerun by their failed jobs never erase each other's:
  GitHub refuses a name twice only within one attempt, as the two `ci-timings`
  of CI run 51461111208 show. Rerun no review by all its jobs: GitHub then
  deletes what the workflow run kept, its spend with it. A run starts only once
  its tier's cap, 0.30 USD for a specialist and 1.50 for a generalist, fits
  beside what was spent and the caps of the runs in flight, else it waits. A
  generalist whose 1.50 can no longer fit starts all the same once 0.75 is left,
  unless the review aborts on a mass failure, capped at what is left, so the
  pull request's cap holds whatever it costs. A run paid for that left no
  result, killed at its deadline, crashed or cancelled, is charged the whole cap
  it was passed, and one whose result reported no cost is charged nothing. A
  review the cap stopped lists every agent it did not run, `over budget:`, in
  `review/not-reviewed.md` and requests changes. A run cut off by its turn
  budget or deadline is not a failure and never runs again: its log is read as
  its report, and the `Read` calls in it decide whether it read its whole diff,
  each unread range a `partial:` gap. A run that ended on an error, a usage
  limit or a call the model's API refused, holds no answer: the harness's text
  is kept apart from what the agent stated, and the finding on a generalist so
  ended quotes it. A generalist whose answer holds a line the review cannot read
  is asked once, for at most 0.30 USD, to rewrite it, and one that skipped
  reported places once, for at most 0.75, to weigh them (ENG-41). Deleting the
  pull request's `review-spend-pr-<N>` artifacts resets its budget, and
  `--max-cost-usd` overrides the cap. The gate decides no review that left an
  agent out. The `review-gate` check it fails then sums up each agent that did
  not run, why, and for a cost cap the reviews' cost, the cap and this reset.
- A stakeholder's comment on a head the agents already reviewed runs none of
  them again: its review reuses the newest review outcome of that head and
  dispatch in `review-reports`, as raised, if it left no gap and no full round
  is due (ENG-47). It states the deterministic findings again, the consent among
  them, and applies the rulings. Its job summary says which run it reused, or
  why its agents ran. No agent is told what a comment says. A comment made while
  a review runs waits for it; of several, the newest one's review runs.
- `ruling: <handle> accepted|rejected — <reason>`, unedited and posted by a code
  owner through no app, settles the finding whose handle the review shows in
  brackets (ENG-37): `accepted` lets it stand, `rejected` calls it wrong. It is
  a nit while the comment stands. A comment that starts with one may hold more,
  one a line. The job summary counts lines ignored.
- Every review writes a token-usage report (ENG-46), `review/usage/report.html`
  and its data, `usage.json`, from the run logs, and the workflow keeps both
  for 90 days as the `review-usage-<N>` artifact once the token scrub passed.
  It shows what each agent's run used and cost by token class, what it was
  handed and which files it read, what the round handed twice, and the
  previous review's figures beside this one's. It only reports: a log,
  fetch or write that fails is a warning and a note on the page, never a
  failed review. `review-run usage --workdir . --out DIR` builds it again from
  the logs of a job.
- CI ends within ten minutes of a push. The slowest chain of jobs sets that; a
  job that grows toward its five-minute limit is split before it fails.
- `review-eval plan` prints how many runs, minutes and dollars an
  evaluation is expected to take. A plan beyond 150 runs is a reason to
  split the change, or to keep its shared-section edit apart from the
  rest.
- A workflow or tool change that makes any step of this loop slower is a
  finding, with the measured time before and after.

## Run CI's gates here

Review is not the only gate a push meets. The coverage floors, the drift
suite, the supply-chain checks and the rest run in CI alone unless they
run here first, and a defect they find costs a round. So CI's gates are
defined once, in [scripts/ci-gates.txt](../scripts/ci-gates.txt): each
line names a gate, whether it fits a small machine, what it needs, its
scope and its command. A job of `ci.yml` runs a gate through
`scripts/ci-gate.sh NAME`; `scripts/ci-local.sh` reads the same list. A
check (ENG-27) fails CI when `ci.yml` writes a gate's command inline,
calls a gate the list does not define, or leaves a gate without a job.
A gate whose job is its definition, because its shards, decoy `HOME` and
artifacts are the job's own (`test`, `scenarios`, `eval`, `benchmark`,
`miri`), is listed with `@job:NAME`, so the runner can still report it.

`scripts/ci-local.sh` runs the fast gates on what the diff against
`origin/main` touches: formatting, clippy, the tests and the unit-line
coverage floor of each touched crate, `mdsmith check .`, Taplo, zizmor
`--offline`, the srs and scenario gate tests, the scenarios of the
requirement ids the diff names, the ENG-34 line limits, and the drift
cases whose injection files the diff touches. `--full` adds the gates
that need disk or the network, `--gate NAME...` runs the ones named, and
`--list` prints the list. Every gate is reported ran, skipped or failed,
with the reason for a skip: a gate that needs a CI runner (the end-to-end
coverage shards, the benchmark, Miri), a core not built, or too little
free disk. The exit status is 1 when a gate failed.

The tool CI runs measures a touched crate's unit coverage here too, through
`cargo run -p coverage -- --crate NAME`, so both leave out the same files and
entry points and hold the same floor. Here only the crate's own unit tests
run; CI also counts the lines another crate's unit tests run.

CI's coverage merge wants every line covered by some test layer, which the
unit layer alone cannot show. So `scripts/uncovered-added.sh` lists the lines
the diff adds that the crate's own unit tests leave uncovered, as a `WARNING`
in the summary that never fails the gate. Cover each with a unit test unless
a test of another layer takes it.

Builds go to `target/ci-local` with `CARGO_PROFILE_DEV_DEBUG=0` and
`CARGO_INCREMENTAL=0`: debug information and the incremental cache are
most of a checkout's build size, and a sandbox's disk is what runs out.
Each run makes its own temporary directory under `TMPDIR`, or `/tmp`,
outside the checkout, and removes it when it ends. Once `release-core`
has built them there, later gates are pointed at the release core and
`calibrate` through `PARINN_RELEASE_CORE` and `PARINN_CALIBRATE`.
Each gate runs in a process tree of its own, so under an agent harness no
scenario sees that harness's process as its own (PRV-15).
A build step is refused, and reported skipped, below
`PARINN_CI_MIN_FREE_GB` of free space. A heavy gate needs 8 GB, a fast one
half that.

With `PARINN_REVIEW_CI_LOCAL=1`, `scripts/review-local.sh`, the other half of
the loop, runs `scripts/ci-local.sh` first and stops when a gate failed.

Main's ruleset refuses a commit without a verified signature. Before a push,
`scripts/pr-blockers.sh --local` names each commit not yet on `origin/main` that
has none; re-sign your branch and push with `--force-with-lease`. Before a PR is
called waiting only on review, `scripts/pr-blockers.sh <number>` names each
unverified commit, conflict, failing check or missing `CI` result left on it.

A newer CI run on a commit replaces the older once it has its `CI` check. The
script and the review gate then leave out what the older one cancelled, such as
a matrix that never expanded, and count the newest run of each other check.

## Result receipts

A result receipt carries the gates' results run here, signed (ENG-42). The
hooks in `.claude/settings.json` and the MCP server in `.mcp.json` run
`parinn` when it is on `PATH`, outside CI, and do nothing otherwise. With
them, each planned check's tool call gets a worktree match before and after
it (REC-27), so its result can bind to the commit's tree (LANE-05). Without
`parinn` on `PATH`, every result stays a claim.

To make a receipt for a commit, print its planned checks:

```sh
parinn result-receipt plan --checks scripts/ci-gates.txt \
  --script templates/result-receipt/check.sh --program scripts/ci-gate.sh
```

Run each printed command as its own Bash tool call, exactly as printed, in
the foreground: never in a loop, a wrapper or a longer command. Then run
`parinn result-receipt make` with the same flags, the commit and its tree.

`make` names on stderr each result left unbound, with why. A result is
unbound when another tool call of any run in the worktree ran between the
check's two worktree matches, when one in the background may still run, or
when the worktree did not match the commit (REC-29). Run each such check
again, by its printed command, once no other work runs in the worktree, or
in a fresh worktree of the commit, then run `make` again. Repeat until every
result binds. Post no receipt that still holds an unbound result.

## Stable

- Every action is fixed to a commit SHA and every tool to its pin.
- No test sleeps to wait, reads the network, or depends on order, a clock
  or unseeded randomness. A step that downloads retries within a bound and
  names the host when it fails.
- A flake has a root cause. No retry, `continue-on-error`, `|| true`,
  skipped test or quarantine turns a failure green. One rerun may confirm
  a failure that is not the change's. The one exception is a job that
  reports and decides nothing, such as the Result receipt workflow
  (ADR-2611290100): it may continue past a refusal when its summary and
  a warning name it.
- No job touches the real `HOME`, `PARINN_HOME` or Claude Code
  configuration (ENG-14), and each workflow holds the least `permissions:`
  it needs, and zizmor stays green.
- No step that runs an agent holds the Claude Code OAuth token: one step in
  each agent job stages it outside the agents' reach, and what an agent job
  keeps is scrubbed of it before any upload (ENG-28; test: `@ENG-28`).

## Actionable

- A failure names the requirement id, scenario, file and line, what was
  expected and what was found.
- It gives the command that reproduces the failure locally, or repairs it,
  such as `mdsmith fix .`.
- The first failing line is near the top of the job summary. A failing job
  uploads what a person needs to debug it.
- The `CI` job names the jobs that failed.
- A gate that reads the repository's records has a drift case (ENG-27).
- A file past its kind's line limit fails CI unless the size list,
  `tooling/engineering/oversize.txt`, lists it, and so does a listed
  file whose lines are not exactly those listed (ENG-34). A file that
  grew must be split; a file that shrank yet stays past its limit must
  have its listed lines lowered, so a regrowth cannot hide behind an old
  number. The size list only shrinks: a listed file that fits, or is
  gone, must leave it, and the review bundle blocks a change that adds a
  file to it or raises a file's listed lines until the stakeholder
  consents (`/consent`) to its diff. To fix a failure, split the file,
  or move a workflow `run:` body into a script under `scripts/`, then
  lower or drop the file's line in the size list.

## Checking it

The `ci-review` skill measures the pipelines against this page and hands
the numbers to the `ci-engineer` agent, which reports and never approves.
Workflow changes are CODEOWNERS-protected, so they land in their own pull
request.
