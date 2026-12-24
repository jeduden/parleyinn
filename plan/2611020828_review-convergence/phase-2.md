---
n: 2
title: "A stakeholder ruling settles a finding"
status: "✅"
result: false
---
# Phase 2: a stakeholder ruling settles a finding

Requirements. This phase changes ENG-37, with a clause in ENG-38. A code
owner's comment `ruling: <handle> accepted|rejected — <reason>` settles
the finding it names: every later review lists it as a nit, settled, and
raises no stall on it. No scenario comes off `@pending`; ENG-37's gains
a step. The first task is phase 1's live check, which passed: the review
of #327 on 24 December 2026 reported "3 new, 0 still open and 6
resolved".

What counts as a ruling. The comments `/consent` counts (ENG-21): a code
owner's, posted through no app, never edited. A comment that starts as a
ruling and settles nothing is counted, with why, in the job summary
(I6). Code alone reads one, and no word of it reaches an agent.

What can be ruled on. Only a finding a reviewing agent raised. A finding
the review raised about itself has no handle, and the review bundle's
deterministic findings never reach the settling code.

A fixed finding that returns. Rulings are read again from the comments
on every review, and nothing about them is kept. So a finding that
returns with no ruling is reopened: it is new and blocks again. One with
a ruling stays settled while its comment stands, as the acceptance
criterion "settled in every later review" asks. Deleting the comment
reopens it.

RED. Tests for each of these, in order:

- A handle is short, stable when a finding moves, and none for what the
  review raised itself.
- A ruling parses only in its form, and the last one on a finding holds.
- A ruled finding is a nit, its stall goes, and the outcome approves only
  when nothing else blocks and the round is a full one.
- A reused outcome is settled with no agent run, and one of an interdiff
  round left with nothing blocking is not reused.
- The collecting script keeps the stakeholder's rulings alone and counts
  the others.

GREEN. `review-run` takes the collected comments as `--rulings`, keeps
its outcome as raised in `review/raised.json` and writes the settled one.
`review-run previous settle` does the same for a reused outcome.

Gate. The ENG-37 scenario passes with its new step, and each of its
drift cases fails its check.
