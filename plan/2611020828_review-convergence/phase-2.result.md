---
n: 2
title: "A stakeholder ruling settles a finding"
status: "✅"
result: true
summary: >-
  ENG-37 now has a code owner's comment, `ruling: <handle> accepted —
  <reason>` or the same with `rejected`, settle the finding it names: the
  posted review shows each finding handle, a settled finding is a nit,
  never stalled, and a review with nothing else blocking approves, from a
  reused review outcome with no agent run. Rulings are read again on
  every review and never kept, and once each blocking finding is settled
  the next review is a full round (ENG-47). The scenario steps, thirteen
  drift cases and ADR-2612240130 land with it; a live ruling waits for
  main.
---
# Phase 2 handoff

## Done

- Phase 1's live check passed: the review of #327 on 24 December 2026
  reported "3 new, 0 still open and 6 resolved".
- `review-run --rulings` applies the stakeholder's rulings
  (`tooling/review-run/src/rulings.rs`). It keeps its review outcome as
  raised in `review/raised.json` and writes the one with the rulings
  applied for the gate.
- A comment's review applies them to a reused review outcome with
  `review-run previous settle`, no agent run. An interdiff round they
  leave with nothing blocking is not reused, since only its full round
  may approve.
- A settled finding makes no interdiff round (`round::of`): once each
  blocking finding of a review is ruled on, the next is a full round.
- `scripts/review-collect-comments.sh` keeps the stakeholder's rulings by
  the rule `/consent` has, in the runner's temporary directory. Each
  comment that starts as a ruling and settles nothing is counted in the
  job summary with why, one a later ruling replaced among them.
- Each finding's handle stands in brackets in the posted review and in
  `review/findings.md`, which lists settled findings apart. It covers the
  finding's whole sentence: until this phase a finding's identity ended
  at the first dash, so one ruling could have settled two findings.
- Found on the way and fixed: a finding an interdiff round carried was
  counted new when only one review had seen it before.

## Verified

- The scenarios @ENG-28, @ENG-37, @ENG-38 and @ENG-47; the tests of
  `review-run`, `engineering` and `drift`; unit line coverage of 99% or
  more in each; the thirteen new drift cases, each caught.
  `scripts/review-verdict.sh` ran against stand-ins for `gh` and `cargo`.

## Not verified

- A live ruling. It needs a stakeholder's comment on a pull request once
  this is on main.
- `scripts/review-local.sh` ran where its agents could not sign in, so
  only its deterministic findings count, the consent this change needs for
  the paths CODEOWNERS assigns. The domain-model agent and the two deep
  generalists read the change as the editing session's own agents
  instead, and what they found is fixed.

## Inherits

- Phase 3 (an author's contest) can name a finding by the same handle,
  `Fid::handle`. The collecting script keeps comments by code owners
  alone, so a contest needs its own filter on the author.
- A reworded finding has a new identity, so a new handle and no ruling.
- `review.yml` and `features/engineering.feature` are at their 500 line
  limits: the next step added to either needs a split first.
