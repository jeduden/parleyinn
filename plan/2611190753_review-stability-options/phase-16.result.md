---
n: 16
title: "A line on a place found sound blocks no review"
status: "✅"
result: true
summary: >-
  A generalist's line at a place whose severity is none is read, as one
  of dropped is, as the dropped line it states, and the review counts
  it in its summary. A finding of another severity, such as note, still
  blocks the review it is in, but no answer holding one is stored, so
  the next review weighs again. The evaluation grades both as the
  review reads them. ENG-41's and ENG-32's scenarios each gain a step;
  no scenario comes off @pending.
---
# Phase 16 handoff

## Done

- The reader the review and the grader share reads a finding of
  severity `none`, as of `dropped`, as a dropped line, and names a
  finding of another severity.
- review-run counts those lines in the review outcome's summary, which
  moves to a module of its own so that outcome.rs stays under ENG-34's
  1000 lines. Its answer store refuses a generalist's answer holding a
  finding of another severity, when it is stored and when it is taken.
- The grader fails such a finding and shows each dropped line off its
  form as the run's slip.
- ENG-41 and ENG-32 say so, and each scenario's new step is bound to a
  check. ENG-41's runs the checkout's review-run with a stand-in
  generalist that answers its weighing: a `none` line approves,
  counted, and a `note` blocks, is not stored, and runs again given the
  store. docs/review-evaluation.md says how the grader reads a
  generalist's severities.
- Five drift cases: `none` read as a finding, the count left out, a
  note's answer stored, the grader passing a finding of another
  severity, and the grader's slip left out.

## Verified

- From a clean build of the merge with main: the workspace's 4,879
  tests, clippy denying warnings, rustfmt, the srs gates, the scenario
  gate, `review-eval check` (242 cases, 75 components), `mdsmith check
  .` and the cucumber scenarios `@ENG-21` to `@ENG-41` that run pass:
  8 scenarios, 83 steps.
- The unit tests cover every line the change adds to review-eval,
  review-run and engineering.
- The drift suite catches the 30 cases that inject a file this
  changes, the five new ones among them, so each check fails on the
  rule as it was.
- `scripts/review-local.sh` against main approves, 10 of 10 agents
  consulted, 0.39 USD, and blocks only on the consent
  `tooling/review-eval/` and `tooling/review-run/` need. Its evaluation
  plans no component. Its two nits are fixed: GREEN named four drift
  cases, and the criterion called the finding that blocks one review a
  slip.

## Next

- A model specialist's line on a citation that holds, which cites no
  id, still blocks the review it is in, as ENG-40 reads it. Its report
  is not stored, so no later review takes the block; 3 of about 2,200
  evaluation logs hold one.
- #203's nit, `docs/srs/09-interfaces.md:253`'s room_create clause
  citing LANE-01 beside LANE-35, goes with the LANE-34 split.
