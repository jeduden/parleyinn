---
n: 7
title: "The recovery key is a composite"
status: "🔲"
result: false
---
# Phase 7: the recovery key is a composite

Requirements. PRV-17's composite clause and PRV-12's commitment at
inception. Rotation, `recovery-key write` and authenticators are M7, so
`@PRV-12` and `@PRV-17` stay `@pending`.

BDD coverage decision: drop the `COMPOSITE_COMMITMENT_BUILT` guard in
`tooling/scenario/tests/bdd/provenance_seats.rs`, so the genesis step
checks the real commitment.

RED. A `minted` key event commits to one `sha384:` digest over a fixed
label, the algorithm set and both public keys in the set's order.

GREEN. Mint both halves into the recovery entry of each key store. The
key event carries the commitment. Regenerate the golden home.

Gate. The genesis step holds; the key store tests pass on each kind.
