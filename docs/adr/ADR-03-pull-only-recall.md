---
id: ADR-03
title: "Pull-only recall"
status: accepted
summary: >-
  Pull-only recall: automatic injection accepts only the `TrustedText`
  type, built from qualifying pins, sanitized structural fields and
  fixed text ParleyInn ships.
---
# ADR-03: Pull-only recall

## Context

Anything ParleyInn puts in front of the model without being asked is a
path an injected instruction can take (I2).

## Decision

**Pull-only recall.** Automatic injection accepts only the `TrustedText`
type. That type can be constructed only from qualifying pins, sanitized
structural fields and fixed text ParleyInn ships.

Rationale: the poisoning evidence in [§3](../srs/03-rationale.md), item
3. The type system enforces the rule, not convention (I2).

## Alternatives

- Per-prompt memory hints (lcm, claude-mem).

## Consequences

Recalled content reaches the model only when the agent calls a recall
tool, inside an untrusted-data envelope (I2).
