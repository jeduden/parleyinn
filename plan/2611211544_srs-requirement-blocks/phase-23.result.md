---
n: 23
title: "A specialist's report and its weighing in requirements of their own"
status: "✅"
result: true
summary: >-
  What a specialist's report is and how the review reads it is ENG-40,
  and how a generalist weighs those reports and how the review reads
  its weighing is ENG-41, word for word, after ENG-39. ENG-28 falls
  from 93 lines to 43 and leaves the srs kind's list. Their citations,
  33 drift cases, two steps, three gate rows and the refusals step,
  split three ways, follow. No scenario comes off @pending.
---
# Phase 23 handoff

## Done

- ENG-40 holds ENG-28's four sentences on a specialist's report, the
  revisions and withdrawals it may state, how the review reads its log
  and how it decides from its reads what it read; ENG-41 holds the four
  on a generalist's weighing and how the review reads it. Both are P0
  and verified by test, word for word, but for ENG-40's third sentence,
  which names the tool that runs the review (ENG-28), and ENG-41's
  first, which names the files ENG-40 writes and that tool. ENG-28
  keeps the rest in 43 lines, and the srs kind lists it no more.
- The refusals check runs in parts, one for each requirement, and
  ENG-28's refusals step splits so: the unknown id for ENG-40, the line
  review-run cannot read for ENG-41, and the paid run and the gate's
  request for ENG-39. ENG-40's scenario takes the reading half of the
  log step and three gate rows; ENG-41's takes the weighing step.
- The gate's report reading, review-run's reading of a log, the log and
  weighing checks, the gate's decision table and ADR-2610300031's note
  cite them. Of the drift cases, 24 move to ENG-40 and 8 to ENG-41; the
  one on a generalist that ended on an error moves to ENG-39, whose
  finding on a run that stated nothing names the error.
- Appendix B counts 37 P0 engineering requirements and Appendix C gives
  both ENG-28's personas in SEC-33's row. The parse gate counts 39
  engineering requirements.
- Carried from earlier reviews: ENG-39's scenario title names the
  unknown id's request, the phase 21 and 22 handoffs say the srs kind
  refuses ENG-28 with its entry lowered, ENG-38's step checks each
  agent it names not reviewed, and the listing check's test lists other
  lines and an unquoted line.

## Verified

- From a clean build of the merge with main, which holds ENG-39 and
  #196: `mdsmith check .`, the srs gates, the scenario gate, the
  workspace's 4,756 tests, clippy denying warnings and rustfmt pass,
  and the cucumber scenarios `@ENG-21`, `@ENG-27`, `@ENG-28`,
  `@ENG-32`, `@ENG-34` and `@ENG-37` to `@ENG-41`: 10 scenarios, 102
  steps. ENG-28, with no entry of its own, is held to the srs kind's 50
  lines: at 51, mdsmith refuses it.
- `review-eval check` finds every case applies: 242 cases, 75
  components. Against main, the evaluation plans no component.
- The drift suite catches the 29 cases that inject a file this changes,
  on the merge with main. Before the merge it also caught the 21 that
  inject the other files a moved case injects: every case ENG-40 and
  ENG-41 hold.
- `scripts/review-local.sh` against main approves: 14 of 14 agents
  consulted, eight nits, 0.58 USD. It blocks only on the consent this
  change asks for. One nit is fixed: the drift case on a generalist
  that ended on an error guards ENG-39. Seven name steps the scenarios
  lack, as ENG-28's did.

## Next

- PRV-12, PRV-08, LANE-34 and LANE-01 are left past 50 lines. PRV-12's
  and PRV-08's splits change requirements ENG-29 guards, so each lands
  with its ADR and the stakeholder's consent; LANE-01's and LANE-34's
  wait for room in `features/lane.feature`.
- Steps the scenarios lack, as ENG-28's did: for ENG-40, a revision or
  withdrawal that applies, one of a place where nothing was stated
  standing as its finding or leaving its note, an outcome derived from
  a run's lines, and the lines past a report's tenth that do not read
  counted together; for ENG-41, a generalist reading its reports from
  files, the 20-line range and a partial weighing never stored or
  reused.
- A stand-in run cut off at its deadline, beside the one cut off at its
  turn budget, for ENG-39's log step.
- The workflow's comment on a review that left an agent out still
  cites ENG-28; it changes with the workflow's next change.
