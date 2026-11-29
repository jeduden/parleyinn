---
n: 16
title: "A line on a place found sound blocks no review"
status: "🔳"
result: false
---
# Phase 16: a line on a place found sound blocks no review

Requirements. ENG-41 changes: a generalist's line at a place whose
severity is `dropped` or `none` is read as the dropped line it states
and counted in the summary, and a finding of any other severity is
kept as blocking but never stored or reused. ENG-32 changes: the
grader counts such a line as the run's slip. Both scenarios gain a
step; no scenario comes off `@pending`. The gate's rules change, so
the stakeholder chooses among the options first.

What happened. The first local review of #203 blocked on
review-security-deep's `review_weighings.rs:403 — none — nothing to
add: …`, a local review on 28 November on a code generalist's `—
note —` beside a blocking finding at its place. The review kept each
as blocking, reported as its word, and the answer store kept the
answer, so each later review of the same files took the block again.

Why. The review reads a severity it does not know as blocking, the
safe side. A `none` at a place keeps nothing there, as `dropped` there
does, which the reader already took as a dropped line. Since 19
November no evaluation run slipped so, 0 of 110, and full reviews did,
2 in about 80 generalist answers; `none` was 8 of the 9 slips seen. A
change to the report rule shows no gain on the cases and takes nine
agent files past their 90 lines.

The rule. The reader the review and the grader share reads a finding
of severity `none`, as of `dropped`, as a dropped line. The review
counts those lines in its summary, and the store refuses a
generalist's answer holding a finding of another severity, when it is
stored and when it is taken. The grader shows each such dropped line
as a slip and fails a finding of another severity.

RED. The reader's, the outcome's, the store's and the grader's unit
tests, the ENG-41 check and the ENG-32 check fail.

GREEN. As the rule. ENG-41, ENG-32, their steps, the checks and
docs/review-evaluation.md say so, and five drift cases prove the
checks.

Gate. The workspace's tests, the srs and scenario gates, the cucumber
scenarios `@ENG-32` and `@ENG-41`, `review-eval check`, `mdsmith check
.` and the drift cases that inject a file this changes pass, and
`scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
