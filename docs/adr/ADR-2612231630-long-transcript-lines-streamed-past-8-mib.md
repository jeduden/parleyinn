---
id: ADR-2612231630
title: "A transcript line is streamed once it is longer than 8 MiB"
status: accepted
summary: >-
  SEC-05 streams a transcript line to the payload store once it is longer
  than 8 MiB, not from the payload threshold. A shorter line is held whole.
  Decided by the stakeholder on 23 December 2026.
---
# ADR-2612231630: a transcript line is streamed once it is longer than 8 MiB

## Context

SEC-05 said transcript lines above the payload threshold, 8 KiB by
default, must not be kept in memory. Ingest reads a source 8 MiB of whole
lines at a time and redacts, classifies and stores a longer line a chunk
at a time.

On 23 December 2026 Jan-Eric (GitHub `jeduden`), the stakeholder, was
asked whether SEC-05 should state 8 MiB or ingest should stream from the
payload threshold. The stakeholder chose to state 8 MiB.

## Decision

- A transcript line longer than 8 MiB is streamed to the payload store and
  never held whole.
- While it streams one, ParleyInn may hold up to 16 MiB of the line's
  structure and up to 32 MiB for one redaction match.
- A line has no length ceiling. A ceiling would refuse the line and lose
  it, against I1.

## Alternatives

- Stream from the payload threshold: not chosen, since ordinary large
  lines would take the newer and slower path.
- Refuse a line above a ceiling: it drops content, against I1.

## Consequences

- A line of 8 MiB or less is held whole, several times over, while it is
  ingested.
- In a streamed line a match is redacted however far apart it starts and
  ends. Each pattern that can match more than 1 MiB is walked over the whole
  string before any of it is written
  ([ADR-2612232245](ADR-2612232245-redaction-regex-automata.md)).
- A cut may let a pattern match what was written by then, so the string is
  written anew. One that takes more than a few such rounds reaches the
  redaction scan limit: only the marker stands for it, counted.
- One difference from a shorter line is left, and only with a pattern of the
  principal's that looks around, such as one with `\b` or `$`. A match that
  starts only because another was cut before it, and one that ends only
  because another was cut after it, may overlap. When one of them, or of
  those they uncover, is longer than 1 MiB, a part of the shorter may stay,
  more may be redacted, or a marker may name another rule. Nothing counts
  this. In eight million lines drawn to provoke it, text stayed in seven.
