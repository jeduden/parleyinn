---
n: 2
title: "The first cut: result-receipt plan, make and check"
status: "✅"
result: true
summary: >-
  parinn result-receipt plan, make and check work in an isolated home:
  make signs a check script's exit statuses with the device key under
  the result_receipt domain tag, and check refuses one changed byte.
  Every result is a claim and the review the author's word, so every
  check is a gap and ENG-42 and ENG-44 stay pending.
---
# Phase 2 handoff

## Done

- `parinn result-receipt plan|make|check` and the domain tag, as
  phase-2.md lists, with the check script template.

## Verified

- The parinn and key unit tests, the end-to-end test and clippy pass.
- `scripts/review-local.sh` against phase 1's head approved.

## Next

- Phase 3: the GitHub action in the tree a release tags, the first
  release, then its pin in `mise.lock` and a job that reports beside
  CI, which needs the stakeholder's consent comment.
