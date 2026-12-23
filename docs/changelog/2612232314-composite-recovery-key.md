---
summary: >-
  A recovery key is a composite of Ed25519 and ML-DSA-87.
---
# A recovery key is a composite of Ed25519 and ML-DSA-87

- A node mints an Ed25519 key and an ML-DSA-87 key as its recovery key,
  and its key event commits to both by one SHA-384 digest that names the
  algorithm set (PRV-12, PRV-17, ADR-2612061900). A key event or a kept
  recovery key of an earlier build is refused, and counted as
  `algorithm_refused` by `parinn verify` and at a node's start. A store
  from an earlier build is not read: regenerate it.
