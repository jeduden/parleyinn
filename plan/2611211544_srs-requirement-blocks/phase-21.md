---
n: 21
title: "What a review may spend and reuse in a requirement of its own"
status: "✅"
result: false
---
# Phase 21: What a review may spend and reuse in a requirement of its own

Requirements. This phase is task 6's fourth pull request, and ENG-28's
second part. ENG-28 holds 166 lines. Its last five sentences say what
a review may spend and what it reuses: each run's cost cap inside the
pull request's, the generalist's reserve and the mass failure; the
list of what it did not review; the answer keys a resumed review
reuses answers under; the answer store; and what stalls. They become
ENG-38, after ENG-37 at the end of §10.5, word for word, in 41 lines,
and ENG-28 keeps the rest in 129. ENG-38 keeps ENG-28's priority and
verification method, P0 and T. Its first sentence names the tool that
runs the review (ENG-28), and where ENG-28 started a generalist once
the mass failure below was decided, it names ENG-38's. No scenario
comes off `@pending`: ENG-38's is live, as ENG-28's is.

Why these next. Each of their scenario steps checks these sentences
alone, so the steps move whole; a step of the runs or of the reading
checks sentences of both. No part changes a reviewer component: the
shared sections cite ENG-28 for text that speaks to the reviewer,
which ENG-28 keeps, not for a report's form, as phase 20 had it.

The citations. The CI page's cost cap, the two decision records it
supersedes in part, the stakeholder paths' record, the spend script,
the review crates' comments on the answer key and the answer store
and five engineering checks name ENG-38. Of the drift cases, 23 move
to ENG-38: the answer store's 6, the spend's 8 on the cap, the runs in
flight and the reserve, the controls' 3 on the cap and the mass
failure, the resumed review's 4, the context left out of the answer
key and a specialist counted toward the mass failure that only left
its diff unread. The spend's 5 on what the gate says of a capped review
stay ENG-28's.

The scenarios. ENG-28's scenario gives ENG-38's its seven steps: the
cost cap, the mass failure, the resumed review, the answer store, a
stored answer removed, the stalled agent and the finding that needs a
ruling. Their bindings read the checkout alone, so the new scenario
starts from it.

The rest. Appendix B counts 34 P0 engineering requirements. Appendix C
gives ENG-38 ENG-28's personas, U8 then U1, in SEC-33's row. The parse
gate counts 36 engineering requirements. The srs kind lists ENG-28 at
129 lines.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass, and the cucumber
  scenarios `@ENG-28`, `@ENG-37` and `@ENG-38`;
- `review-eval check` finds every case applies, and the evaluation
  plans no component;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
