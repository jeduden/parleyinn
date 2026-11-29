---
n: 17
title: "A specialist's line that does not read is its generalist's to weigh"
status: "✅"
result: false
---
# Phase 17: a line that does not read, weighed by its generalist

Requirements. ENG-40 changes: a specialist's finding-shaped line that
does not read, in no form or citing an id no requirement or invariant
has, is kept in its report at the place it names, marked `in no form:`,
listed in `review/ignored.json` and counted; only one that names no
file and line stays its own blocking finding. ENG-41: a weighing that
answers a kept line nowhere is partial. ENG-38 and ENG-39 name only a
line that names no file and line. ENG-32: the grader shows a kept line
as the run's slip, takes it for no finding a case wants, and fails a
case that forbids a finding at its place. The scenarios gain steps; no
scenario comes off `@pending`. The gate's rules change, so the
stakeholder chooses among the options first.

What happened. The review of #204 blocked on srs-review-requirements'
first line, which cited no id and doubted the scenarios had changed.
Of about 30 reviews since 28 November, 3 blocked on such a line alone,
each at a place it named. A reader of forms cannot tell a line that
says all is well from one that states a defect; the generalist can.

The rule. The reader keeps such a line as `path:line — in no form:
<the line>`, at the place its first part names, a revision that moves
a finding at its new place, and keeps a line its specialist wrote in
that form again, quoted whole. The report's derived outcome names the
kept lines. review-run counts them in the summary and decides partial
a weighing that answers one nowhere. The specialists' instructions
stay as they are.

RED. The reader's, review-run's and the grader's unit tests, the
ENG-40 and ENG-41 checks and the ENG-32 check fail.

GREEN. As the rule. ENG-32 and ENG-38 to ENG-41, their steps, the
checks, docs/review-evaluation.md and the review record say so; drift
cases prove the checks. Two generalist cases, one that keeps a true
kept line and one that drops a false one, pass on their models.
Phase 16's three nits land with it.

Gate. The workspace's tests, the srs and scenario gates, the cucumber
scenarios `@ENG-32` and `@ENG-38` to `@ENG-41`, `review-eval check`,
`mdsmith check .` and the drift cases that inject a file this changes
pass, and `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
