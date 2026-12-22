---
n: 3
title: "The §4.5 decisions as ADR files"
status: "✅"
result: true
summary: >-
  ADR-01 to ADR-10 are one file each, §4.5 is a catalog over them, and
  only an ADR file now defines an ADR id.
---
# Phase 3 result

## Handoff

- The id gate no longer counts a §4.5 bullet as an ADR's definition.
  The drift case "the SRS citing an ADR with no file" is caught by it
  and is no longer a known gap.
- Each record keeps §4.5's decision, alternatives and rationale. Its
  context and consequences are new, short text.
