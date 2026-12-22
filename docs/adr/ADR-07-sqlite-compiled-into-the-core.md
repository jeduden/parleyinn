---
id: ADR-07
title: "SQLite compiled into the core"
status: accepted
summary: >-
  SQLite compiled into the core, through `rusqlite` with SQLite and
  FTS5 bundled.
---
# ADR-07: SQLite compiled into the core

## Context

The store needs full-text search, and CON-02 wants one core executable
per target.

## Decision

**SQLite compiled into the core**: through `rusqlite` with SQLite and
FTS5 bundled (chosen in
[ADR-2610050528](ADR-2610050528-language-rust-typescript.md)). The
dependency ADR that records the driver, with its module row, is
[ADR-2610110553](ADR-2610110553-sqlite-rusqlite.md). Spike S2's FTS5
measurements carry over.

Rationale: CON-02: bundled SQLite links into the core executable. In S2
both pure-Go drivers passed the FTS5, cancellation and WAL checks with
50 concurrent connections and were 10–31% apart at 10M events (ncruces
slower); modernc links `os/exec` and `net` (SEC-01) and has no
encrypting VFS (OQ-04).

## Alternatives

- Pure-Go drivers (withdrawn with the Go core).

## Consequences

Encryption of the store stays open (OQ-04).
