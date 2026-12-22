---
n: 1
title: "The commitment is SHA-384 and names its hash"
status: "✅"
result: false
---
# Phase 1: the commitment is SHA-384 and names its hash

Requirements. REC-31 in part, REC-17 kept. No scenario leaves
`@pending`: `@REC-31` also needs seals.

BDD coverage decision: `@REC-17` keeps passing. No `@S<n>` scenario
applies.

RED. A unit test holds HMAC-SHA-384 to RFC 4231's vectors. A test reads
an event's commitment as `sha384:` and 96 hex digits.

GREEN. Add a record digest type to the record crate beside the SHA-256
one, which ids, fingerprints and the audit chain keep. Its text form
names its hash. The registry reserves `sha3-384` and `sha512`. The
commitment uses it. `meta` records the new encoding. Regenerate the
golden home.

Gate. `@REC-17` and the golden home tests pass; fmt, clippy and
`mdsmith check .` pass.
