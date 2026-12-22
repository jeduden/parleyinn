---
n: 4
title: "Every key and signature names its algorithm"
status: "✅"
result: true
summary: >-
  Public keys, signatures and key seeds read `ed25519:<hex>`, and a seat
  certificate and a key event hold a signature list. A refused one is
  counted as `algorithm_refused`. Result receipts and the key list keep
  their form until phase 9.
---
# Phase 4 handoff

## Handoff

Gate: `@PRV-11`, `@SEC-22` and the golden home tests pass.

- `key::algorithm::SignatureAlgorithm` is the registry. `ml-dsa-87` is
  registered and refused as unimplemented until a later phase links it.
- `verify` takes a signature list and reads the algorithm set from the
  public key. The signed bytes start with `parinn signature v2` and name
  the set; a result receipt still signs under `v1`.
- `PublicKey::to_hex` and `Signature::to_hex` are the bare forms that
  result receipts and the key list keep until phase 9.
- `parinn verify`, and every command that starts the node, `parinn
  ingest` and `parinn mcp` among them, count `algorithm_refused`. The
  restore hook counts such a refusal as `restore_failed`.
- PRV-11's text does not name the algorithm set yet; phase 6 writes it.
