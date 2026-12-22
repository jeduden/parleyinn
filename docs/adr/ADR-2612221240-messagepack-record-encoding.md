---
id: ADR-2612221240
title: "The record's canonical encoding is MessagePack"
status: accepted
summary: >-
  On the stakeholder's choice of 4 December 2026, the record's hash
  chain, commitments, signed bytes and canonical digests move from RFC
  8785 JSON to one strict MessagePack encoding before 1.0.0 (REC-32).
  The audit chain and result receipts stay JSON. It supersedes in part
  ADR-2610142219, ADR-2610142221 and ADR-2612061441. It moves the
  bytes PRV-12's key events are signed over, and the named human security
  reviewer, Jan-Eric (`jeduden`), approved that on 22 December 2026
  (ENG-29).
---
# ADR-2612221240: the record's canonical encoding is MessagePack

Accepted on the stakeholder's choice of 4 December 2026, recorded in
[plan 2612220757](../../plan/2612220757_messagepack-record-encoding/plan.md).

It moves the bytes that key events and certificates are signed over, which
PRV-12 rests on, so ENG-29 asks for a named human security reviewer's
approval. Jan-Eric (`jeduden`) gave it on 22 December 2026 by choosing
"Approve" on that question in the project thread.

## Context

ADR-2610142219, ADR-2610142221 and ADR-2612061441 take signatures and
digests over RFC 8785 JSON. Bytes travel as hex there, so encoded events
are a third larger and a post-quantum signature twice its size. Changing
the encoding after 1.0.0 would leave a second format to keep.

## Decision

- The record's one canonical encoding is the MessagePack encoding of the
  structured value, as SRS §8.3 fixes it (REC-32).
- A decoder accepts only the bytes it would write itself.
- The audit chain, a file read by hand, result receipts, harness input
  and MCP stay JSON.
- Before 1.0.0 the formats change in place, with no old-format reader.

## Alternatives

- **RFC 8785 JSON, as before.** A published standard, at the sizes
  above.
- **Protobuf or CBOR.** Protobuf has no canonical form, and the CBOR
  crate probed does not write its deterministic order.

## Consequences

- This record supersedes in part ADR-2610142219, ADR-2610142221 and
  ADR-2612061441: the encoding they name, for the record only.
- The code writes RFC 8785 until the plan's phases 3 to 5 switch it.
- The codec's crate is a dependency decision of its own (ENG-18).
