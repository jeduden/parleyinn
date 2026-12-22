---
n: 2
title: "The hash chain is SHA-384 and an unknown hash is refused"
status: "🔲"
result: false
---
# Phase 2: the hash chain is SHA-384 and an unknown hash is refused

Requirements. REC-31 in part, REC-10 changed. No scenario leaves
`@pending`.

BDD coverage decision: `@REC-10` keeps passing. `@REC-31`'s refusal is
proved by an end-to-end test until seals let the scenario run.

RED. An end-to-end test rewrites one chain digest to an unknown hash and
runs `parinn verify`: exit 3, an audit entry and the failure count. A
second test opens a store of the old encoding and gets a counted,
audited error that says to regenerate it.

GREEN. Event hashes, previous hashes, seen heads and every chain head
an act, a purge or a node identity change event carries use the record
digest. The store and `verify` refuse a hash that `meta` does not
record. Regenerate the golden home.

Gate. The two tests, `@REC-10` and `@REC-17` pass.
