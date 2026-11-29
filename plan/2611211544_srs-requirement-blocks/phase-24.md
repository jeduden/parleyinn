---
n: 24
title: "The steps ENG-39 to ENG-41's scenarios lack"
status: "✅"
result: false
---
# Phase 24: The steps ENG-39 to ENG-41's scenarios lack

Steps. Phase 23's review named sentences of ENG-39, ENG-40 and ENG-41
that no step checks, as ENG-28's scenario checked none of them. Each
gets a step, or a clause of one, and a check that runs the checkout's
review-run with a stand-in for the `claude` command line:

- ENG-39's log step reads a run killed at its deadline after it read
  its whole diff, its log ending with no result, beside the one cut
  off at its turn budget: it is consulted, and the review decided on
  its finding, not run again.
- ENG-40 gets a step on how a report is assembled: a revision and a
  withdrawal that apply, a revision of a place where nothing was
  stated and a withdrawal of one, a revision that moves a finding, an
  outcome derived from a run's lines when it answered none or one they
  contradict, and the lines past a report's tenth that do not read.
- ENG-41's weighing step adds the 20-line range: one holding the place
  is whole, one a line longer is partial. A new step holds a generalist
  told to read its reports from their files, and a partial weighing
  never stored, so the next review runs the generalist again.

The text. ENG-40 says a finding moves only by its withdrawal and a new
line, so a revision that names its old place first is in no form, as
the gate reads it. Its list of what is set aside gains the note a
withdrawal of nothing leaves, which review-run has set aside and
counted since 7 November 2026; the report no longer keeps it.

Drift. Each check lands with drift cases (ENG-27): three for the
assembly, one for the deadline and three for the weighing. The
review's nit on the unknown id gets the unit test that decides it.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass, and the cucumber
  scenarios `@ENG-27` and `@ENG-39` to `@ENG-41`;
- `review-eval check` finds every case applies;
- the drift suite catches the seven new cases, and the shards' planned
  loads stay well within a drift job's five minutes;
- `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
