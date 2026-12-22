---
n: 2
title: "The hash chain is SHA-384 and an unknown hash is refused"
status: "✅"
result: true
summary: >-
  Each writer's hash chain is SHA-384 and names its hash. A digest of
  another hash, and a store of an older encoding, are refused, counted,
  audited and exit 3.
---
# Phase 2 handoff

Event hashes, previous hashes, cited heads, fork refusals and the chain
head of a node identity change event are record digests. `meta` records
`rfc8785+sha384+hmac-sha384/3`. `parinn verify`, `status` and `rebuild`
count `digest_refused` and `store_format_refused`; `parinn ingest`
counts the latter. Hook handlers and the MCP server still count such a
refusal under their own failure counters.

Phase 3 inherits these SHA-256 uses to move or to keep with a reason:
the search index's canonical digest and a purge's commitments digest.
