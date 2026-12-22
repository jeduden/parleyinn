---
n: 4
title: "Every key and signature names its algorithm"
status: "🔲"
result: false
---
# Phase 4: every key and signature names its algorithm

Requirements. PRV-12 and PRV-11 changed in form only, on ADR-2612061900.
Ed25519 stays the one algorithm. No scenario leaves `@pending`.

BDD coverage decision: `@PRV-11` keeps passing. The tag parser gets
unit tests and a fuzz target (ENG-07).

RED. A bare hex key or signature, an unknown tag, and a signature list
that lacks an algorithm its set names are each refused, counted and
audited.

GREEN. A closed registry: `ed25519`, `ml-dsa-87`, and `slh-dsa-128s`
reserved. Keys read `ed25519:<hex>`. A certificate and a key event hold
a signature list. The signed bytes move to a new label that names the
algorithm set. The verifier takes the set from the key, never from the
signature object. Fingerprints stay SHA-256, over the tagged form.
Result receipts and the key list keep their form until phase 9.
Regenerate the golden home.

Ask the domain model agent about each new name first.

Gate. `@PRV-11`, `@SEC-22` and the golden home tests pass.
