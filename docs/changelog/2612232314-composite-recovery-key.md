---
summary: >-
  A recovery key is a composite of Ed25519 and ML-DSA-87.
---
# A recovery key is a composite of Ed25519 and ML-DSA-87

- A node mints an Ed25519 key and an ML-DSA-87 key as its recovery key,
  and its key event commits to both by one SHA-384 digest that names the
  algorithm set (PRV-12, PRV-17, ADR-2612061900). `parinn verify` and a
  node's start refuse a key event of an earlier build, and count it as
  `algorithm_refused`. Upgrade note: no home of an earlier build is
  read, so move `~/.parinn` (or `$PARINN_HOME`) aside and ingest again.
