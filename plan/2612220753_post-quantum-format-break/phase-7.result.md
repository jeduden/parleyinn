---
n: 7
title: "The recovery key is a composite"
status: "✅"
result: true
summary: >-
  A node mints an Ed25519 and an ML-DSA-87 key as its recovery key, and
  `minted` commits to both by one `sha384:` digest that names the
  algorithm set. A classical-only commitment or key store entry is
  refused, counted as `algorithm_refused`, and says to regenerate.
---
# Phase 7 handoff

## Handoff

Gate: the genesis step of `@PRV-12` holds, and the key store tests pass
on each kind. A pending scenario is never run, so the step was run in a
working copy whose scenario was cut to its first three steps with
`@pending` off, by `cargo test -p scenario --test bdd -- --tags
@PRV-12`. `@SEC-10`'s bound steps were run the same way.

- This phase closes no scenario, and no phase of this plan takes
  `@PRV-12`, `@PRV-17` or `@SEC-10` off `@pending`. The first two wait
  for M7, which brings rotation, `parinn recovery-key write` and
  authenticators. `@SEC-10` waits for backup (M3), the at-rest key (M5)
  and its launch clause (M7), as §12.2 and plan 2609292012's table say.
- `key::recovery` holds `RecoveryKey`, `RecoveryPublicKey` and
  `RecoveryDigest`. The recovery key has no way to sign yet: the
  composite signature comes with rotation in M7.
- A key event's `recovery` reads
  `{"algorithm_set": ["ed25519", "ml-dsa-87"], "digest": "sha384:<hex>"}`.
- The recovery entry reads `ed25519:<hex>,ml-dsa-87:<hex>`, seeds only.
- The ML-DSA-87 key is expanded on a thread with a 4 MiB stack, within a
  deadline of 10 seconds. Phase 8 can use `on_own_stack` for signing and
  for expanding the device key; move it out of `recovery.rs` then.
- A start on an older format's `minted` fails as an algorithm refusal,
  so it is counted and audited.
- `@SEC-10` as written runs only `parinn status` and `parinn backup
  create` before its key steps, and `parinn status` alone starts no
  node, so those steps need a node started first.
