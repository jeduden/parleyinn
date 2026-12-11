---
id: ADR-2612081000
title: "The post-quantum signatures: ML-DSA-87 through the ml-dsa crate"
status: proposed
scope: dependencies
summary: >-
  The ML-DSA-87 half of every hybrid key and signature (FIPS 204) comes
  from RustCrypto's ml-dsa crate, pure Rust, beside ed25519-dalek, behind
  the signature trait, with randomness drawn through the getrandom trait
  and no signing in a rebuild path. The crate has never been independently
  audited, so a hybrid signature needs both halves, and Ed25519 stays the
  backstop. libcrux-ml-dsa is the fallback.
---
# ADR-2612081000: ML-DSA-87 through ml-dsa

Proposed on 8 December 2026. It carries out the stakeholder's rulings of
6 and 8 December 2026: ML-DSA-87 is the one level, 1.0.0 waits for hybrid
recovery keys (ADR-2612061900), and a node requires hybrid signatures.
It is accepted with the change that links the crate (ENG-18, ENG-26).

## Context

ADR-2612061900 makes the recovery key a composite of an Ed25519 key and
an ML-DSA-87 key, and the seat certificates, key events and long-term
seals hybrid. The core opens no socket and starts no program (I4), so the
crate must be computation only. Signing may be randomized, so it stays out
of every rebuild path (I10); verification is a pure function of bytes and
the key set.

## Decision

| Module   | Purpose                                                        | License           | Maintenance                                       |
| -------- | -------------------------------------------------------------- | ----------------- | ------------------------------------------------- |
| `ml-dsa` | ML-DSA-87 keys from a seed, signing and verification, FIPS 204 | Apache-2.0 OR MIT | Active; RustCrypto organisation, 0.1.2, unaudited |

- Features: default off, with `zeroize` on. Neither `pkcs8` nor `alloc`
  from the defaults is needed, since keys are stored as seeds. The crate's
  own `getrandom` feature stays off: a seed is drawn through ADR-2610142220's
  trait, so a test replaces it.
- It brings, all computation: `module-lattice`, `ctutils`, `cmov`, `shake`,
  `keccak`, `sponge-cursor` and `num-traits`, beside the `hybrid-array`,
  `signature`, `crypto-common`, `digest` and `zeroize` the core has. The
  reach test lists them when the crate is linked.
- A hybrid signature is both signatures over the same bytes, naming the
  algorithm set; either failing rejects the object, counted and audited.
- The level is a recorded parameter, so a change is a rotation.

## Alternatives

- **`libcrux-ml-dsa`.** Formally verified arithmetic, but pre-release
  (0.0.x), with a verification bug fixed in 0.0.8 (RUSTSEC-2026-0077), and a
  larger tree. The fallback if `ml-dsa` is refused.
- **Writing ML-DSA in ParleyInn.** Hand-rolled lattice cryptography in a
  security product: rejected.
- **C bindings (`pqcrypto`, `aws-lc-rs`).** C code behind the core, against
  the reach test's pure-computation rule.

## Consequences

- Before this is accepted, link the crate in a branch and check that the
  reach test, `cargo deny`, the licenses and an `unsafe` scan of the tree
  (`keccak` has optional assembly) pass; the check is not done yet.
- No independent audit exists. The hybrid rule bounds the risk: a break in
  `ml-dsa` alone forges nothing, since Ed25519 must also verify.
- Revisit when an audit is published or a RUSTSEC advisory lands.
- Seal and key-event sizes grow by about 4.6 KB per ML-DSA-87 signature
  (ADR-2612061900).
