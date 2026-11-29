---
n: 17
title: "A specialist's line that does not read is its generalist's to weigh"
status: "✅"
result: true
summary: >-
  A specialist's finding-shaped line that does not read, in no form or
  citing an id no requirement or invariant has, is kept in its report at
  the place it names, marked in no form, listed and counted, and its
  generalist must weigh it: a weighing that answers it nowhere is
  partial. Only a line that names no file and line still blocks on its
  own. The evaluation grades a kept line as the review reads it. ENG-40's
  and ENG-41's scenarios gain steps; no scenario comes off @pending.
---
# Phase 17 handoff

## Done

- The shared reader keeps such a line as `path:line — in no form:
  <line>` and reads it back as one, a revision that moves a finding at
  its new place, and keeps a line its specialist wrote in that form
  again, quoted whole. A report's derived outcome names its kept lines.
- review-run lists each kept line in `review/ignored.json`, counts it
  in the summary and takes it as a place its generalist must answer.
- The grader shows a kept line as the run's slip, takes it for no
  finding a case wants and fails a case forbidding a finding there. A
  generalist's run record holds its weighing.
- ENG-32 and ENG-38 to ENG-41, their steps, the checks,
  docs/review-evaluation.md and ADR-2610300031 say so. A new ENG-41
  check runs the checkout's review-run with a stand-in generalist that
  drops a kept line, answers another place alone and keeps it; ENG-40's
  check holds the summary to the count.
- Two generalist cases; drift cases for each new check. Phase 16's
  nits: ENG-41 says a line gives `dropped` or `none`, its check covers
  both, a test compares its message, and one pins the grader's
  consultant exemption. The severities check's unit test keeps the
  checkout, as the crate's other review checks do.

## Verified

- From a clean build of the merge with main: the workspace's 4,906
  tests, clippy denying warnings, rustfmt, the srs and scenario gates,
  `review-eval check` (244 cases, 75 components), `mdsmith check .` and
  the cucumber scenarios `@ENG-21` to `@ENG-41` that run pass: 9
  scenarios, 92 steps.
- The unit tests cover every line the change adds to review-gate,
  review-run, review-eval, engineering and drift.
- The drift suite catches the 68 cases that inject a file this
  changes.
- The two new cases pass 2 of 2 runs each on sonnet, no slip, beside
  one case of each other kind (12 of 12 runs, 0.86 USD): no generalist
  instruction changes.
- `scripts/review-local.sh` against #204's head merged with main asked
  for changes on one finding: a line its specialist wrote in the kept
  form went unlisted and uncounted. That and four of its six nits are
  fixed; the other two name a test that exists and an end-to-end case
  the unit layer proves. The review of the fixes approves, 8 of 8
  agents consulted, 0.28 USD, blocking only on the consent
  `tooling/review-gate/` and `tooling/review-run/` need; its one nit is
  fixed.

## Next

- The specialists' report sections still say an unknown id refuses a
  report; the review is the more lenient on purpose.
