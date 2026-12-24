---
summary: >-
  Keys and signatures name their algorithm.
---
# Keys and signatures name their algorithm

- Every stored public key, signature and key seed names its signature
  algorithm, as `ed25519:<hex>`, and a seat certificate and a key event
  hold a signature list (ADR-2612061900). A key or signature that names
  none, or one that is not implemented, is refused, and counted as
  `algorithm_refused` by `parinn verify` and at a node's start. Result
  receipts and the device key list are unchanged. Upgrade note: no home of
  an earlier build is read, so move `~/.parinn` (or `$PARINN_HOME`) aside
  and ingest again.
