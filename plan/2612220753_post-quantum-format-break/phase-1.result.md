---
n: 1
title: "The commitment is SHA-384 and names its hash"
status: "✅"
result: true
summary: >-
  The commitment is HMAC-SHA-384 and reads `sha384:`. The record crate
  has a record digest type whose text names its hash. Merged in pull
  request #287.
---
# Phase 1 handoff

`record::digest::RecordDigest` is SHA-384 written `sha384:` and 96 hex
digits, and reads back no other hash. The registry reserves `sha3-384`
and `sha512`. `@REC-17` passes.
