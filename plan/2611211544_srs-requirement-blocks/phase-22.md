---
n: 22
title: "How a review's runs end in a requirement of its own"
status: "🔳"
result: false
---
# Phase 22: How a review's runs end in a requirement of its own

Requirements. This phase is task 6's fifth pull request, and ENG-28's
third part. ENG-28 holds 129 lines. Its last ten sentences say how a
run of the review's agents ends and what the review posts when one did
not run: a run cut off, one that stated nothing, one that did not run,
one that was charged, the one run again after its backoff, the runs a
cost cap or a refused credential stopped, a specialist run in parts,
the agents left out, and the step that posts failing without posting a
review and saying why in its check. They become ENG-39, after ENG-38
at the end of §10.5, word for word, in 42 lines, and ENG-28 keeps the
rest in 93. ENG-39 keeps ENG-28's priority and verification method, P0
and T. Its second sentence names the tool that runs the review
(ENG-28) where it said the tool, and its last the step's check
(ENG-28) where it said that check. No scenario comes off `@pending`:
ENG-39's is live, as ENG-28's is.

The split step. ENG-28's step on how the review reads every run's log
checks sentences of both. It splits in two, each half bound to the
same check run on its own modes: how a run ended, cut off after it
read its diff, cut off before it stated anything or with no model
call, goes to ENG-39; how its log is read, part of its diff read, a
line that is no finding, one off its form and one in no form, stays
ENG-28's.

The scenarios. ENG-28's scenario gives ENG-39's its steps on the
backoff, the parts and what the gate says when it fails to decide, the
endings half of the log step, and 17 of the gate table's 30 rows:
those where the gate fails without posting, and the one where it posts
the request for changes an unknown id makes. The row of a failed CI,
which ENG-28's approval decides, stays. The gate's step reads the
workflow and the job that holds the key, so ENG-39's scenario reads
the workflow and finds that job first.

The citations. The engineering checks on the parts, the capped review,
the controls and the refusals, the gate's agents left out and its
decision table, review-run's outcome, the decision script and the two
decision records' notes cite ENG-39. Of the drift cases, 20 move to
ENG-39: the capped review's 5, the parts' 3, 4 on how a run ended, 3
on a run never run again and 5 on what the gate refuses or posts. One,
a report ending with another outcome than it answered, is caught by a
row the table moved, so it runs ENG-39's scenario. The workflow's
comment on a review that left an agent out stays ENG-28's: changing it
would make the workflow a stakeholder path of this change for a
comment, so it changes with the workflow's next change.

The rest. Appendix B counts 35 P0 engineering requirements. Appendix C
gives ENG-39 ENG-28's personas, U8 then U1, in SEC-33's row. The parse
gate counts 37 engineering requirements. The srs kind lists ENG-28 at
93 lines.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass, and the cucumber
  scenarios `@ENG-28`, `@ENG-38` and `@ENG-39`;
- `review-eval check` finds every case applies, and the evaluation
  plans no component;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
