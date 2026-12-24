---
n: 2
title: "A stakeholder ruling settles a finding"
status: "✅"
result: true
summary: >-
  ENG-37 now has a code owner's comment, `ruling: <handle> accepted —
  <reason>` or the same with `rejected`, settle the finding it names: the
  posted review shows each finding handle, a ruled finding is a settled
  nit, never stalled, and a review with nothing else blocking approves, a
  reused review outcome with no agent run. Rulings are read again on
  every review and never kept. The scenario step, nine drift cases and
  ADR-2612240130 land with it; a live ruling waits for main.
---
# Phase 2 handoff

## Done

- Phase 1's live check passed: the review of #327 on 24 December 2026
  reported "3 new, 0 still open and 6 resolved".
- `review-run --rulings` settles what the stakeholder ruled on
  (`tooling/review-run/src/rulings.rs`). It keeps its outcome as raised in
  `review/raised.json` and writes the settled one for the gate.
- A comment's review settles a reused outcome with `review-run previous
  settle`, no agent run. An interdiff round the rulings leave with
  nothing blocking is not reused, since only its full round may approve.
- `scripts/review-collect-comments.sh` keeps the stakeholder's rulings by
  the rule `/consent` has, in the runner's temporary directory.
- Each finding's handle stands in brackets in the posted review and in
  `review/findings.md`, which lists settled findings apart.

## Verified

- The ENG-37 scenario with its new step, and the other review
  scenarios; unit and end-to-end tests of `review-run`, `engineering`
  and `drift`; the drift suite's 222 cases for the files changed since
  main, each caught.

## Not verified

- A live ruling. It needs a stakeholder's comment on a pull request once
  this is on main.
- The agents' findings on this change: `scripts/review-local.sh` ran
  where they could not sign in, so only its deterministic findings count,
  the consent this change needs for the paths CODEOWNERS assigns.

## Inherits

- Phase 3 (an author's contest) can name a finding by the same handle,
  `Fid::handle`. The collecting script keeps comments by code owners
  alone, so a contest needs its own filter on the author.
- A reworded finding has a new identity, so a new handle and no ruling.
- `review.yml` and `features/engineering.feature` are at their 500 line
  limits: the next step added to either needs a split first.
