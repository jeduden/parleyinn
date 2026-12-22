---
n: 1
title: "The record crate has a strict MessagePack codec"
status: "✅"
result: false
---
# Phase 1: the record crate has a strict MessagePack codec

Requirements. ENG-18 and ENG-26 for `rmp-serde` and `serde`, ENG-07 for
the new decoder. No scenario changes state. No stored format changes.

BDD coverage decision: the ENG-18 scenario and the reach test. Unit
tests hold golden vectors and every refusal.

RED. A unit test reads golden vectors: the same value encodes to the
same bytes. The decoder refuses each of these:

- a longer integer or string header
- unsorted or duplicate map keys
- an unknown or absent field
- text where bytes belong
- trailing bytes
- a float, or an integer outside ±(2^53 - 1)
- input over the size or depth limit

GREEN. Write an ADR for `rmp-serde` (`rmp` comes with it and is no direct
dependency), with the probe results in
the project files (`pq-migration/encoding-probes/`) quoted in it as its
evidence.
Add the codec to the record crate. It decodes, re-encodes and compares,
and accepts only identical bytes. Typed structs are positional arrays.
Byte fields are `bin`. No hashed type holds a `HashMap`, and
`serde_json`'s `preserve_order` stays off. A golden vector with a
free-form object fails if that changes. Add a fuzz target.

CODEOWNERS names the manifests, so ask the stakeholder once. If the ADR
is refused, the fallback is the JSON hash form: mark this plan `⛔`.

Gate. The codec tests, the reach test, `cargo deny` and the ENG-18
scenario pass.
