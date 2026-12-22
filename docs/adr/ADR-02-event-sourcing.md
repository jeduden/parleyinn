---
id: ADR-02
title: "Event sourcing"
status: accepted
summary: >-
  Event sourcing: every derived artifact, including the effect of
  every act, is rebuilt from the writer logs a node holds.
---
# ADR-02: Event sourcing

## Context

ParleyInn has to show what happened, undo the effect of bad data and
reproduce what it derived, without losing the record.

## Decision

**Event sourcing.** Every derived artifact, including the effect of
every act, is rebuilt from the writer logs a node holds.

Rationale: Makes verification, rollback, and forensic replay possible
(I5, I10).

## Alternatives

- Mutable tables.

## Consequences

Code that builds a derived artifact reads no clock or randomness (I10).
