---
id: ADR-2612230415
title: "A long transcript line is held whole in memory"
status: accepted
summary: >-
  SEC-05 lets ingest keep a transcript line of any length in memory while
  it redacts and classifies it, instead of streaming it. A very long line
  can use much memory. No hook reads a transcript's lines. Decided by the
  stakeholder on 22 December 2026.
---
# ADR-2612230415: a long transcript line is held whole in memory

## Context

SEC-05 said long transcript lines must not be held in memory. Secret
redaction and source classification each read a whole line. Keeping the
wording needed a streaming parser and streaming redaction.

On 22 December 2026 Jan-Eric (GitHub `jeduden`), the stakeholder, was
asked whether to reword SEC-05 or to stream long lines, with the note
that a huge line would still cost memory. The stakeholder chose to
reword SEC-05.

## Decision

- Ingest MAY keep a transcript line whole in memory while it redacts and
  classifies it.
- A line has no length ceiling. A ceiling would refuse the line and lose
  it, against I1.
- Content above the payload threshold still goes to the payload store.

## Alternatives

- Stream long lines, keeping SEC-05's wording: not chosen, since it
  needs new parsing and redaction code, and redaction in pieces can miss
  a secret.
- Refuse a line above a ceiling and count it: it drops content, against
  I1.

## Consequences

- One enormous line can use much memory, and can end the process that
  ingests it: `parinn ingest`, the MCP server or `parinn result-receipt
  make`.
- No hook reads a transcript's lines, so a long line adds nothing to a
  hook budget (NFR-02, I9).
- Streaming redaction stays possible later, in a new record.
