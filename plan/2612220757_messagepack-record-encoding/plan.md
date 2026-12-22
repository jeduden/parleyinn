---
id: 2612220757
title: "The record is encoded as MessagePack"
status: "🔲"
summary: >-
  Before 1.0.0, the record's canonical encoding moves from RFC 8785 JSON
  to strict MessagePack through rmp-serde: stored content, commitments,
  the hash chain, canonical digests, certificates and key events.
model: opus
depends-on: [2609292012]
---
# The record is encoded as MessagePack

## Goal

Store, hash and sign one MessagePack encoding of the record before
1.0.0, so that no second format has to be kept afterwards.

## Context

The stakeholder chose this on 4 December 2026. The design is in the
project files, `pq-migration/pq-migration-design.md`, §15.11 to §17. It
says:

- The typed event model's MessagePack bytes are what is stored, hashed
  and, from M8, sent to peers.
- SQLite keeps searchable columns beside them.
- Decoding is strict: decode, re-encode and compare.
- `rmp-serde` needs an ADR first. If it is refused, JSON stays.

Before 1.0.0 nothing is migrated. [Plan 2612220753, the post-quantum
format break](../2612220753_post-quantum-format-break/plan.md), leaves
this change out.

What the plan reuses:

- the golden home's `regenerate` test;
- the store's refusal of an encoding it does not write;
- the value rules of the record crate's `canonical` module.

It rejects a hand-written MessagePack codec, because the library's
encoder is already deterministic for typed values. It also rejects
`rmp-serde` alone, which accepts second spellings.

## Order against the post-quantum plan

Plan 2612220753 changes which digest and signature is taken. This plan
changes the bytes it is taken over. Both edit the same functions, so
each switch here follows the phase there that edits them first. Below,
"PQ n" is phase n of that plan.

- Phases 1 and 2 can start now, beside PQ phases 1, 4, 5 and 6.
- Phase 3 follows PQ 1, the SHA-384 commitment.
- Phase 4 follows PQ 2 and PQ 3, the SHA-384 chain and canonical
  digests.
- Phase 5 follows PQ 4, the tagged signatures. PQ 8 should follow
  phase 5, so hybrid certificates and their tests are written once, over
  the final bytes.
- PQ 7 and PQ 9 are independent of this plan.

## Rules for every phase

- Change formats in place. No old-format reader, migration or shim.
- A phase that changes a stored format regenerates the golden home with
  `cargo test -p parinn --test e2e_golden_home -- --ignored regenerate`.
  When two such pull requests collide, the later one regenerates again.
- No release is cut until every phase has landed.
- One thread takes one phase and ends when its pull request merges.

## Out of scope

- The audit log stays RFC 8785 JSON lines, a file read by hand.
- Result receipts, settings, harness input and MCP stay JSON.
- The peer wire and bundles (M8, M9) and seals (M7). They are built on
  these bytes when their milestones arrive.

## Tasks

1. Add the codec and its ADR: phase 1
2. Change the SRS: phase 2
3. Switch stored content and commitments: phase 3
4. Switch the hash chain and canonical digests: phase 4
5. Switch certificates and key events: phase 5

## Execution

| Phase | Model | Needs         | Gate                                                  |
| ----- | ----- | ------------- | ----------------------------------------------------- |
| 1     | opus  | none          | The codec refuses every second spelling in its tests  |
| 2     | opus  | none          | The scenario gate passes                              |
| 3     | opus  | 1, 2, PQ 1    | `@REC-17` passes; a JSON-encoded store is refused     |
| 4     | opus  | 3, PQ 2, PQ 3 | `parinn verify` refuses a second spelling of a header |
| 5     | opus  | 1, 2, PQ 4    | `@PRV-11` passes over MessagePack signed bytes        |

## Phases

<?catalog
glob:
  - "phase-*.md"
  - "phase-*.result.md"
sort: numeric:n
header: |

  | # | Status | Phase |
  |---|--------|-------|
row-expr: |
  [if result {
    "|  | ↳ | \(summary) |"
  }, if !result {
    "| \(n) | \(status) | [\(title)](phase-\(n).md) |"
  }][0]
footer: |

?>

| #   | Status | Phase                                                                      |
| --- | ------ | -------------------------------------------------------------------------- |
| 1   | 🔲     | [The record crate has a strict MessagePack codec](phase-1.md)              |
| 2   | 🔲     | [The SRS names MessagePack as the record's canonical encoding](phase-2.md) |
| 3   | 🔲     | [Event content is committed and stored as MessagePack](phase-3.md)         |
| 4   | 🔲     | [The hash chain and canonical digests use MessagePack](phase-4.md)         |
| 5   | 🔲     | [Certificates and key events are signed as MessagePack](phase-5.md)        |
<?/catalog?>

## Acceptance Criteria

- [ ] Stored content, commitments, the hash chain, canonical digests,
  certificates and key events use one MessagePack encoding
- [ ] Bytes that are not that encoding are refused, counted and audited
- [ ] A store of the JSON encoding is refused with an error that says to
  regenerate it
- [ ] `rmp` and `rmp-serde` are listed through an accepted ADR
