---
n: 24
title: "The steps ENG-39 to ENG-41's scenarios lack"
status: "✅"
result: true
summary: >-
  ENG-39 to ENG-41's scenarios hold the steps their sentences lacked: a
  run killed at its deadline, how a report is assembled, the 20-line
  range, the report files and a partial weighing never stored. ENG-40
  says a finding moves only by its withdrawal, and sets aside the note
  a withdrawal of nothing leaves. Seven drift cases prove the checks.
  No scenario comes off @pending.
---
# Phase 24 handoff

## Done

- ENG-39's log step reads a run killed at its deadline after it read
  its whole diff, its log ending with no result, beside the one cut
  off at its turn budget.
- ENG-40's new step runs the checkout's review-run on eight shapes of
  a specialist's lines, from a revision that applies to twelve lines
  that do not read, and holds each report, blocking finding, set-aside
  list and summary to ENG-40.
- ENG-41's weighing step adds the 20-line range. A new step holds a
  generalist told to read its reports from their files, and a store
  that keeps the specialist's answer but not the partial weighing.
- ENG-40's text: a finding moves only by its withdrawal and a new
  line; the note a withdrawal of nothing leaves is set aside and
  counted, as review-run has done since 7 November 2026.
- Seven drift cases: three for the assembly, one for the deadline and
  three for the weighing. The store's case first passed: the run id
  holds a generalist's own key, not the one its answer is stored under.
  The check now names any answer stored but the specialist's.
- The unknown id's nit has the unit test that decides it.

## Verified

- From a clean build of the merge with main, which holds #162:
  `mdsmith check .`, the srs gates, the scenario gate, `review-eval
  check` (242 cases, 75 components), the workspace's 4,785 tests,
  clippy denying warnings, rustfmt and the cucumber scenarios
  `@ENG-27`, `@ENG-28` and `@ENG-37` to `@ENG-41` pass: 7 scenarios, 57
  steps.
- The drift suite catches the 3 cases that inject a file this changes
  and the 47 that inject a source the new cases edit, the seven among
  them. Planned, the heaviest of the 24 drift shards rises from 122 s
  to 130 s; on main's last run the slowest drift job took 174 s of 300.
- `scripts/review-local.sh` against main approves: 9 of 9 agents, 3
  nits, 0.44 USD; the evaluation plans no component. The nits, gaps and
  a store that do not read taken as empty, are fixed, and the review of
  the fix approves with no finding, 0.12 USD.

## Next

- PRV-12, PRV-08, LANE-34 and LANE-01 are left past 50 lines. PRV-12's
  and PRV-08's splits change requirements ENG-29 guards, so each lands
  with its ADR and the stakeholder's consent; LANE-01's and LANE-34's
  wait for room in `features/lane.feature`.
- The workflow's comment on a review that left an agent out still
  cites ENG-28; it changes with the workflow's next change.
