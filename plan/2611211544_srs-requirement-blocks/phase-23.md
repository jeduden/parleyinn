---
n: 23
title: "A specialist's report and its weighing in requirements of their own"
status: "✅"
result: false
---
# Phase 23: A specialist's report and its weighing in requirements of their own

Requirements. This phase is task 6's sixth pull request, and ENG-28's
last part. ENG-28 holds 93 lines. Its last eight sentences say what a
specialist's report is and how the review reads it, then how a
generalist weighs those reports and how the review reads its weighing.
They become ENG-40, in 39 lines, and ENG-41, in 22, after ENG-39 at
the end of §10.5, word for word. ENG-28 keeps the rest in 43, under the
srs kind's 50, and leaves the kind's list. Both keep ENG-28's priority
and verification method, P0 and T. ENG-40's third sentence names the
tool that runs the review (ENG-28) where it said the tool; ENG-41's
first names the files ENG-40 writes and that tool. No scenario comes
off `@pending`: theirs are live, as ENG-28's is.

The split step. ENG-28's step on what review-run names instead of
passing by checks sentences of three requirements. It splits three
ways, each bound to its part of the refusals check: the unknown id
named and kept out of the report goes to ENG-40, the generalist's line
review-run cannot read to ENG-41, and the paid run run once, with the
gate posting the request rather than failing, to ENG-39.

The scenarios. ENG-40's takes the reading half of the log step and the
gate rows of a request, a revision and a withdrawal of a place where
nothing was stated; ENG-41's takes the weighing step. Both start from
the repository checkout, which is all their bindings read.

The citations. The gate's report reading, review-run's reading of a
log, the log and weighing checks, the gate's decision table and the
note of the record that put the review in code cite them. Of the drift
cases, 24 move to ENG-40 and 8 to ENG-41, each run by the check it ran.
The one on a generalist that ended on an error moves to ENG-39: the
finding it names the error in is ENG-39's, on a run that stated nothing.

The rest. Appendix B counts 37 P0 engineering requirements. Appendix C
gives both ENG-28's personas, U8 then U1, in SEC-33's row. The parse
gate counts 39 engineering requirements. The srs kind lists four
requirements past 50 lines.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass, and the cucumber
  scenarios `@ENG-28`, `@ENG-39`, `@ENG-40` and `@ENG-41`;
- `review-eval check` finds every case applies, and the evaluation
  plans no component;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
