---
id: ADR-2612081000
title: "The post-quantum signatures: ML-DSA-87 through the ml-dsa crate"
status: accepted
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
Accepted on 22 December 2026 with the change that links the crate (ENG-18,
ENG-26).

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
| `ml-dsa` | ML-DSA-87 keys from a seed, signing and verification, FIPS 204 | Apache-2.0 OR MIT | Active; RustCrypto organisation, 0.1.3, unaudited |

- Features: default off, with `zeroize` on. `pkcs8` is not needed, since
  keys are stored as seeds. The crate's own `getrandom` feature stays off:
  a seed is drawn through ADR-2610142220's trait, so a test replaces it.
- `alloc` stays off too. It would box the keys and save stack, but `cargo
  metadata`, which the reach test and the license texts read, then lists
  `pkcs8`, `spki`, `der` and `base64ct`, which no build links.
- Signing is deterministic (FIPS 204's optional variant), so it draws no
  randomness.
- It brings, all computation: `module-lattice`, `ctutils`, `cmov`, `shake`,
  `keccak`, `sponge-cursor` and `num-traits` (whose build script runs
  `autocfg` at build time), beside the `hybrid-array`, `signature`,
  `crypto-common`, `digest`, `block-buffer`, `const-oid`, `typenum`,
  `cpufeatures`, `cfg-if` and `zeroize` the core has. The reach test lists
  them.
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

- Checked on 22 December 2026 with the crate linked: the reach test,
  `cargo deny check licenses bans sources`, the license texts (ENG-30,
  ENG-31) and `cargo audit` report nothing against the new crates. Unit
  tests hold key generation, signing and verification to NIST's ACVP
  vectors for FIPS 204.
- The `unsafe` scan of the new crates' sources: none in `ml-dsa`,
  `module-lattice`, `ctutils` or `shake`. `cmov` has `unsafe` casts and
  inline assembly for its constant-time select on x86 and Arm. `keccak`
  has no `asm!`; on aarch64 it detects SHA-3 at run time and uses
  intrinsics in `unsafe` functions. `sponge-cursor` casts its state to
  bytes and marks one branch unreachable, both `unsafe`. `num-traits` has
  one unchecked float-to-integer conversion.
- Measured on x86_64 Linux, 1 KiB messages, medians: in a release build,
  key from seed 0.25 ms, sign 0.46 ms (99th percentile 2.5 ms), verify
  0.24 ms; in a debug build 19 ms, 20 ms (99th percentile 130 ms) and
  17 ms. A release program that calls it grows by about 145 KB.
- Stack, since without `alloc` a key is about 100 KiB of it: signing needs
  about 540 KiB in a release build and 1.2 MiB in a debug build, verifying
  310 KiB and 730 KiB. A debug build would overflow the 1 MiB main thread
  of a Windows program, so the change that first calls it from the core
  runs it on a thread with a stack sized for it.
- No independent audit exists. The hybrid rule bounds the risk: a break in
  `ml-dsa` alone forges nothing, since Ed25519 must also verify.
- Revisit when an audit is published or a RUSTSEC advisory lands.
- Seal and key-event sizes grow by about 4.6 KB per ML-DSA-87 signature
  (ADR-2612061900).
