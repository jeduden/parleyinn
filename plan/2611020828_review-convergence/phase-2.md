---
n: 2
title: "A stakeholder ruling settles a finding"
status: "✅"
result: false
---
# Phase 2: a stakeholder ruling settles a finding

Requirements. This phase changes ENG-37, with a clause each in ENG-38 and
ENG-47. A code owner's comment `ruling: <handle> accepted|rejected —
<reason>` settles the finding it names: every later review lists it as a
settled nit, never stalled. No scenario comes off `@pending`; ENG-37's
gains a step, and ENG-47's says that a settled finding is not open. The
first task is phase 1's live check, which passed: the review of #327 on
24 December 2026 reported "3 new, 0 still open and 6 resolved".

What counts as a ruling. The comments `/consent` counts (ENG-21): a code
owner's, posted through no app, never edited. A comment that starts as a
ruling and settles nothing is counted, with why, in the job summary
(I6). Code alone reads one, and no word of it reaches an agent.

What can be ruled on. Only a finding a reviewing agent raised. A finding
the review raised about itself has no handle, and the review bundle's
deterministic findings never reach the settling code.

Which round follows. A settled finding is not open, so a review whose
blocking findings are all ruled on is followed by a full round at once,
the only kind that may approve. Any other open blocking finding makes an
interdiff round, which checks the settled one again or carries it with
the rest: no agent is told of a ruling (ENG-47).

A fixed finding that returns. Rulings are read again from the comments
on every review, and nothing about them is kept. So a finding that
returns with no ruling is reopened: it is new and blocks again. One with
a ruling stays settled while its comment stands, as the acceptance
criterion "settled in every later review" asks. Deleting the comment
reopens it.

RED. Tests for each of these, in order:

- A handle is short, stable when a finding moves, differs wherever two
  sentences do, and is none for what the review raised itself.
- A ruling parses only in its form, and the last one on a finding holds.
- A settled finding is a nit, never stalled, and the review approves only
  when nothing else blocks and the round is a full one.
- A reused review outcome takes the rulings with no agent run, and one of
  an interdiff round they leave with nothing blocking is not reused.
- A previous review whose blocking findings are all settled makes a full
  round, and one with another open makes an interdiff round.
- The collecting script keeps the stakeholder's rulings alone and counts
  the others, and each comment that settled nothing is counted with why.

GREEN. `review-run` takes the collected comments as `--rulings`, keeps
its review outcome as raised in `review/raised.json` and writes the one
with the rulings applied. `review-run previous settle` applies them to a
reused review outcome. The choice of round (`round::of`) reads them too.

Gate. The ENG-37 and ENG-47 scenarios pass with what they gained, and
each of the thirteen drift cases fails its check.
