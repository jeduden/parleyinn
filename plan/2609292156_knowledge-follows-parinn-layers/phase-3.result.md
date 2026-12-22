---
n: 3
title: "The §4.5 decisions as ADR files"
status: "✅"
result: true
summary: >-
  ADR-01 to ADR-10 are one file each, §4.5 is a catalog over them, and
  @ENG-26 now fails when the SRS cites an ADR that has no file.
---
# Phase 3 result

## Handoff

- ENG-26's scenario checks every ADR id cited under `docs/srs`. The
  drift case for it is no longer a known gap.
- §13 (OQ-33) no longer names the id of a draft ADR that never landed
  on main. It still links the closed pull request.
- Each record keeps §4.5's decision, alternatives and rationale. Its
  context and consequences are new, short text.
