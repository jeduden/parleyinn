---
id: ADR-08
title: "Harness adapter interface"
status: accepted
summary: >-
  Harness adapter interface for transcript parsing and hook I/O in the
  core, and for run control in the launcher.
---
# ADR-08: Harness adapter interface

## Context

Each harness has its own transcript formats and hook I/O, and they
change between versions.

## Decision

**Harness adapter interface** for transcript parsing and hook I/O in the
core, and for run control in the launcher.

Rationale: Contains format churn; enables future harnesses
([§1.4](../srs/01b-scope.md)).

## Alternatives

- Claude Code specifics throughout.

## Consequences

A harness adapter is not a component; its two parts sit in the core and
in the launcher ([§4.2](../srs/04-reference-architecture.md)).
