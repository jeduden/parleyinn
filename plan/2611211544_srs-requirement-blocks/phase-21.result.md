---
n: 21
title: "What a review may spend and reuse in a requirement of its own"
status: "✅"
result: true
summary: >-
  What a review may spend and what it reuses is ENG-38, word for word,
  after ENG-37: each run's cost cap inside the pull request's, the
  generalist's reserve and the mass failure, the list of what it did
  not review, the answer keys, the answer store and what stalls. ENG-28
  falls from 166 lines to 129. Their citations, 23 drift cases and seven
  scenario steps follow. No scenario comes off @pending.
---
# Phase 21 handoff

## Done

- ENG-38 holds ENG-28's last five sentences, word for word, P0 and
  verified by test: each run's cost cap inside the pull request's 5 US
  dollars, with the generalist's reserve and the mass failure that
  starts no generalist; the list beside the review outcome of each agent
  not reviewed whole; the answer keys a resumed review reuses answers
  under; the answer store; and the agent whose gap recurs and the
  finding kept three reviews, both stalled. Its first sentence names the
  tool that runs the review (ENG-28), and ENG-28 starts a generalist
  once ENG-38's mass failure is decided, where it said the one below,
  and cites ENG-38 where it names a cost cap. ENG-28 keeps the rest in
  129 lines.
- ENG-38's scenario takes ENG-28's seven steps on the cost cap, the
  mass failure, the resumed review, the answer store, a stored answer
  removed, the stalled agent and the finding that needs a ruling, bound
  as before; it starts from the repository checkout, which is all their
  bindings read.
- The CI page's cost cap, the two decision records it supersedes in
  part, the stakeholder paths' record, the spend script, the review
  crates' comments on the answer key and the answer store and five
  engineering checks cite ENG-38. Of the drift cases, 23 move to ENG-38,
  and the spend's 5 on what the gate says of a capped review stay
  ENG-28's.
- Appendix B counts 34 P0 engineering requirements and Appendix C gives
  ENG-38 ENG-28's personas in SEC-33's row. The parse gate counts 36
  engineering requirements. The srs kind lists ENG-28 at 129 lines.

## Verified

- Merged with main, which holds #187, #188 and #190, from a clean
  build: the srs gates, the scenario gate, the workspace's 4,730
  tests, clippy denying warnings, rustfmt and the cucumber scenarios
  `@ENG-21`, `@ENG-27`, `@ENG-28`, `@ENG-32`, `@ENG-34`, `@ENG-37` and
  `@ENG-38` pass: 7 scenarios, 82 steps. `mdsmith check .` passes, and
  with its entry lowered to 128 lines the srs kind refuses ENG-28.
- `review-eval check` finds every case applies: 242 cases, 75
  components. Against main, the evaluation plans no component.
- The drift suite catches the 13 cases that inject a file this
  changes, 3 of them ENG-38's.
- `scripts/review-local.sh` against main approves: 14 of 14 agents
  consulted, no finding, 0.46 USD. It blocks only on the consent this
  change asks for. Against #190's head it had kept two nits. One is
  fixed: ENG-28 cites ENG-38 where it names a cost cap. The other,
  that ENG-38 names only the agent stalled where the domain model's
  Stalled covers the finding kept three reviews too, misreads the
  sentence: its "as MUST" names that finding stalled as well.

## Next

- ENG-28's other parts, each its own pull request: the runs and what
  the review posts when one did not run, then the specialist's report,
  how the tool reads it and the generalist's weighing. A step of the
  runs and one of the reading each check sentences of both, so the
  runs' part splits them, each half bound to the same check.
- LANE-01's split waits for room in `features/lane.feature`.
