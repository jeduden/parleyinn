---
id: ADR-04
title: "Hermetic SQL kernel by default"
status: accepted
summary: >-
  Hermetic SQL kernel by default: SQLite, compiled into the core, on a
  read-only connection to the store; an external Python kernel as
  optional P2.
---
# ADR-04: Hermetic SQL kernel by default

## Context

The kernel lets an agent aggregate over large history without reading it
all into its context.

## Decision

**Hermetic SQL kernel by default.** The kernel is SQLite, compiled into
the core ([ADR-07](ADR-07-sqlite-compiled-into-the-core.md)), on a
read-only connection to the store. An external Python kernel is
optional, at P2.

Rationale: SQL is made for aggregating the record. The store is SQLite
already, so the kernel adds no dependency. SQLite's authorizer, progress
handler and heap limit give what CMP-03 to CMP-05 ask. These are the
allow-list, the read-only connection, the step budget and the memory
limit. No Python runtime is needed (CON-03).

Spike S5 led to the stakeholder decision of 13 October 2026. It set 30
aggregation tasks. In each of Lua and SQL, all 90 of Claude's solutions
passed, written without running them. The SQL was half the size of the
Lua.

## Alternatives

- Starlark, the prior default.
- Lua.
- A Python or Jupyter kernel as default.

## Consequences

Risk: step-by-step logic reads less plainly in SQL; S5's stateful tasks
all passed.
