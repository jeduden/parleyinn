---
id: ADR-09
title: "Redact before storage"
status: accepted
summary: >-
  Redact before storage: the record is lossless with respect to
  post-redaction content.
---
# ADR-09: Redact before storage

## Context

Tool output and files an agent reads can carry secrets, and the record
keeps what it stores.

## Decision

**Redact before storage.** The record is lossless with respect to
post-redaction content.

Rationale: A secret that is never written cannot leak from backups,
indexes, or recall.

## Alternatives

- Store raw, redact on read.

## Consequences

Trade-off recorded as OQ-05.
