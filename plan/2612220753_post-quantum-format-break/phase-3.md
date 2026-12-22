---
n: 3
title: "Canonical digests are SHA-384"
status: "✅"
result: false
---
# Phase 3: canonical digests are SHA-384

Requirements. REC-31 for canonical digests and segment digests. No
scenario leaves `@pending`.

BDD coverage decision: unit and end-to-end tests, since `@ADM-08` and
`@REC-21` are still pending.

RED. The search index's canonical digest reads as `sha384:`. A
tombstone whose commitments digest names no hash, or another one, is
refused by `parinn verify` as a digest, at its address. No canonical
digest is stored or printed (ADM-08), so there is none to refuse.

GREEN. Move each derived artifact's canonical digest, and the
commitments digest a tombstone holds, to the record digest. List in
the Handoff every SHA-256 use that stays and the reason it stays.

Gate. The workspace tests and `mdsmith check .` pass.
