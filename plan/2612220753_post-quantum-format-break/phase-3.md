---
n: 3
title: "Canonical digests are SHA-384"
status: "🔲"
result: false
---
# Phase 3: canonical digests are SHA-384

Requirements. REC-31 for canonical digests and segment digests. No
scenario leaves `@pending`.

BDD coverage decision: unit and end-to-end tests, since `@ADM-08` and
`@REC-21` are still pending.

RED. The search index's canonical digest reads as `sha384:`, and
`parinn verify` refuses a SHA-256 one, counted and audited.

GREEN. Move each derived artifact's canonical digest to the record
digest. List in the Handoff every SHA-256 use that stays and the reason
it stays.

Gate. The workspace tests and `mdsmith check .` pass.
