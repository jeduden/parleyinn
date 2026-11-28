---
n: 22
title: "How a review's runs end in a requirement of its own"
status: "✅"
result: true
summary: >-
  How a review's runs end and what it posts when one did not run is
  ENG-39, word for word, after ENG-38: a run cut off, one that stated
  nothing or did not run, one that was charged, the one run again after
  its backoff, the parts, the agents left out and the step that posts
  failing and saying why. ENG-28 falls from 129 lines to 93. Their
  citations, 20 drift cases, four steps, half of a fifth and 17 gate
  rows follow. No scenario comes off @pending.
---
# Phase 22 handoff

## Done

- ENG-39 holds ENG-28's last ten sentences, word for word, P0 and
  verified by test. Its second names the tool that runs the review
  (ENG-28) where it said the tool, and its last the step's check
  (ENG-28) where it said that check. ENG-28 keeps the rest in 93 lines.
- ENG-39's scenario takes ENG-28's steps on the backoff, the parts and
  what a gate that fails to decide says, now naming the job that posts
  by the reviewer app's key, and 17 of the gate table's 30 rows: those
  where the gate fails without posting, and the unknown id's request.
  The step on how the review reads every run's log is split, each half
  bound to the log check run on its own modes: how a run ended for
  ENG-39, how its log is read for ENG-28.
- The engineering checks on the parts, the capped review, the controls
  and the refusals, the gate's agents left out and its decision table,
  review-run's outcome, the decision script and the two decision
  records' notes cite ENG-39. Of the drift cases, 20 move to ENG-39; the
  report ending with another outcome than it answered runs ENG-39's
  scenario, whose row catches it.
- Appendix B counts 35 P0 engineering requirements and Appendix C gives
  ENG-39 ENG-28's personas in SEC-33's row. The parse gate counts 37
  engineering requirements. The srs kind lists ENG-28 at 93 lines.

## Verified

- `mdsmith check .` passes, and the srs kind refuses ENG-28 at 92
  lines.
- The srs gates and the scenario gate pass, and the cucumber scenarios
  `@ENG-21`, `@ENG-27`, `@ENG-28`, `@ENG-32`, `@ENG-34`, `@ENG-37`,
  `@ENG-38` and `@ENG-39`: 8 scenarios, 86 steps. The workspace's 4,729
  tests, clippy denying warnings and rustfmt pass.
- `review-eval check` finds every case applies: 242 cases, 75
  components. Against the ENG-38 branch, the evaluation plans no
  component.
- The drift suite catches the 45 cases that inject a file this changes
  or the gate's report check, 9 of them ENG-39's.
- `scripts/review-local.sh` against the ENG-38 branch approves: 14 of
  14 agents consulted, two nits, 0.54 USD. It blocks only on the
  consent this change asks for. Its first run asked for one change,
  made: ENG-39's scenario found the posting job by ENG-28's step that
  one job holds the key and runs no agent. One nit is fixed: the mode
  test reads a fake checkout. The other, that no stand-in run ends on
  its deadline, is a gap ENG-28's step had too.

## Next

- ENG-28's last part, its own pull request: the specialist's report
  and how the tool reads it, then the generalist's weighing, two
  requirements. The refusals step checks sentences of both, so it
  splits as the log step did.
- A stand-in run cut off at its deadline, beside the one cut off at its
  turn budget, for ENG-39's log step.
- The workflow's comment on a review that left an agent out still
  cites ENG-28; it changes with the workflow's next change.
- LANE-01's split waits for room in `features/lane.feature`.
