---
n: 5
title: "ML-DSA-87 is linked into the core"
status: "✅"
result: true
summary: >-
  ml-dsa 0.1.3 is linked into the key crate and ADR-2612081000 is
  accepted. Unit tests hold it to NIST's ACVP vectors. A debug build
  needs more than 1 MiB of stack to sign, so its first caller in the
  core needs a thread sized for it.
---
# Phase 5 handoff

## Handoff

`PostQuantumKey` (`mint`, `from_seed`, `public`, `sign`) and `verifies`
live in `crates/key/src/post_quantum.rs`. Signing is deterministic, with
an empty FIPS 204 context. Which bytes a signature covers, and its kind,
are left to phases 7 to 9.

Measured on x86_64 Linux, 1 KiB messages, medians:

| Figure                 | Release build | Debug build   |
| ---------------------- | ------------- | ------------- |
| Sign (99th percentile) | 0.46 ms (2.5) | 20 ms (130)   |
| Verify                 | 0.24 ms       | 17 ms         |
| Peak stack to sign     | about 540 KiB | about 1.2 MiB |
| Peak stack to verify   | about 310 KiB | about 730 KiB |

The release `parinn` executable grows by about 3.5 KB, mostly license
text, since nothing calls the code yet. A release program that does call
it grows by about 145 KB.

The next phase that calls it from the core runs it on a thread with a
stack sized for it: a debug build overflows the 1 MiB main thread of a
Windows program. The advisories check and the `unsafe` scan are in the
ADR.

The crate is the thirteenth shipped direct dependency, at ENG-18's target
of 13. Pull request #292 set that target, not this phase.
