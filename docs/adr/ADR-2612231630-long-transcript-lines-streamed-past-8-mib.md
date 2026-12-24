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
  structure, a string of up to 6 MiB whole, and up to 32 MiB to redact a
  longer one.
- Every match in a longer string is found before any of the string is written.
  So it is redacted as one held whole is, but for the extra cases of the
  redaction scan limit below.
- A line has no length ceiling. A ceiling would refuse the line and lose
  it, against I1.

## Alternatives

- Stream from the payload threshold: not chosen, since ordinary large
  lines would take the newer and slower path.
- Refuse a line above a ceiling: it drops content, against I1.
- Write a string while its matches are still searched: a match found later can
  let a redaction rule match text before it that is written by then. In eight
  million lines drawn to provoke it, such text stayed in seven, uncounted.

## Consequences

- A line of 8 MiB or less, and a string of 6 MiB or less in a longer one, is
  held whole, several times over, while it is ingested.
- In a longer string a match is redacted however far apart it starts and ends.
  Each redaction rule that can match more than 1 MiB is walked over the whole
  string ([ADR-2612232245](ADR-2612232245-redaction-regex-automata.md)); the
  others are searched in a buffer that holds each of their matches whole.
- Such a string is read several times: for its length, for its matches and to
  write it. Each reading must give the same bytes, so when the transcript
  changes meanwhile, ingest starts again from its ingest position.
- Such a string reaches the redaction scan limit where one held whole does,
  and in three cases more: with more than 262,144 matches, the most held at a
  time; when one redaction rule's walk reads the same text again more than
  eight times over; and when a redaction rule cannot be walked. Only the
  limit's marker then stands for it, counted. That drops text that is no
  secret, as the limit already does: SEC-08 lets nothing be written before it
  is redacted.
