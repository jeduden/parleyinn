---
id: ADR-10
title: "Deterministic structural landmarks"
status: accepted
summary: >-
  Deterministic structural landmarks in v1, not LLM-written headlines.
---
# ADR-10: Deterministic structural landmarks

## Context

The landmark index is part of the restore block, so what a landmark says
reaches the model without being asked for.

## Decision

Landmarks in v1 are **deterministic and structural**.

Rationale: headlines written from untrusted free text would reopen the
injection path. Determinism supports I10. LMK-06 (P2) asks for
natural-language headlines for trusted spans. Those come only from a
deterministic template over trusted fields, and call no model (CMP-09).

## Alternatives

- LLM-written headlines.

## Consequences

Landmarks are built from structural fields, not from the text of the
events they cover.
