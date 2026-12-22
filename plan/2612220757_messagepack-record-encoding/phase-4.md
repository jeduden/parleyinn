---
n: 4
title: "The hash chain and canonical digests use MessagePack"
status: "🔲"
result: false
---
# Phase 4: the hash chain and canonical digests use MessagePack

Requirements. REC-10 and ADM-08 in the new encoding, and phase 2's new
requirement. Its scenario leaves `@pending` if every step can run.

BDD coverage decision: `@REC-10` keeps passing. The new scenario covers
the refusal of a second spelling.

RED. `parinn verify` refuses a stored row whose bytes are a second
spelling of its value, counted and audited.

GREEN. Hash `prev_hash` and the header's MessagePack bytes. Take each
derived artifact's canonical digest over MessagePack. Change the
encoding name in `meta`. Delete the header's hand-written JSON writer.
Regenerate the golden home.

Gate. `@REC-10`, the new scenario and the golden home tests pass.
