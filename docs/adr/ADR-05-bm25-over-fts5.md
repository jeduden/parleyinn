---
id: ADR-05
title: "BM25 over SQLite FTS5, no embeddings in v1"
status: accepted
summary: >-
  BM25 over SQLite FTS5; no embeddings in v1.
---
# ADR-05: BM25 over SQLite FTS5, no embeddings in v1

## Context

Recall needs a search over the record on the machine that holds it.

## Decision

The search index is **BM25 over SQLite FTS5**, with no embeddings in v1.

Rationale: it is deterministic, it calls no model at ingest, and no
extra data leaves the machine. Scroll did well with BM25.

## Alternatives

- Vector search.
- Hybrid search.

## Consequences

The search index is a derived artifact of the SQLite store
([ADR-07](ADR-07-sqlite-compiled-into-the-core.md)).
