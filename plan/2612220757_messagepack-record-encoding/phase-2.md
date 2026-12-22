---
n: 2
title: "The SRS names MessagePack as the record's canonical encoding"
status: "🔲"
result: false
---
# Phase 2: the SRS names MessagePack as the record's canonical encoding

Requirements. SRS 8.3 changed, and one new requirement for strict,
lossless decoding with its `@pending` scenario. No code.

BDD coverage decision: the new scenario stays `@pending` until phase 4.

Write:

- The hash chain, commitments, signed bodies and canonical digests use
  the canonical MessagePack encoding of the typed value.
- Every digest and signature is taken over an encoding of the decoded
  value. A decoder refuses bytes that are not that encoding, counted and
  audited.
- The audit chain keeps RFC 8785, as do result receipts. Harness input
  and MCP stay JSON.

Consult the domain model agent on each new term. ENG-29 does not name
these requirements; confirm that before the pull request.

Gate. The scenario gate and `mdsmith check .` pass.
