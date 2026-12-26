---
id: ADR-2612251038
title: "I1 names capture off as an exception, and I6 lets one audit entry count many like cases"
status: accepted
summary: >-
  ENG-29's record of a change to I1 and I6. I1's closed list of
  exceptions gains what a node's agents see or produce while a recorded
  principal act keeps capture off or paused. I6 says that one
  audit entry may count many like cases, and what it must name. Each
  now says why.
---
# ADR-2612251038: capture off in I1, counted audit entries in I6

Accepted on 26 December 2026 by Jan-Eric (GitHub `jeduden`), the named
security reviewer. Asked "Approve this invariants text as security reviewer, and
merge it?", with old and new text side by side, they chose "Approve and merge".
It changes the words of two invariants, so ENG-29 asks for that approval.

## Context

**I1.** OWN-11 and ADM-02 let the principal turn capture off, a widening
principal act. I1 lists its exceptions as a closed set: redaction, purge
and retention. Capture off is not among them. Read strictly, I1 and
ADM-02 cannot both hold.

**I6.** I6 asks that every failed or redacted operation is counted,
logged and visible. It does not say whether a thousand redactions by one
rule need a thousand audit entries. Pins omitted over the pin budget
already are named by id and count, audited. Redactions get one entry
each, and a large transcript can hold very many.

## Decision

[docs/srs/invariants.md](../srs/invariants.md) changes in two places.

1. **I1's exceptions** gain: "what the node's agents see or produce while
   the node's principal has turned capture off or paused capture, unless
   ingest later records what those agents saw or produced". I1 then says why
   each exception is recorded: "so each exception can be looked up".
2. **I6** gains: "One audit entry may stand for many like cases, so that
   repeats bury no failure. That entry must name the operation, the rule or
   cause, the number of cases, and when the first and the last one
   happened. ParleyInn must still count every case."

What the words mean:

- The exception holds only while the act does. It removes nothing already
  recorded, and the acts that turn capture off and on bound it.
- What the harness's transcripts still hold may be ingested later. What
  ingest then records is no exception, and I1 covers it from there on.
- Only the principal's act opens the exception. Capture that stops
  because of a failure is still a loss under I1 and a failure under I6.
- A counted entry changes how cases are logged, not whether: every case
  is still counted.

## Alternatives

- **Leave I1 and argue that nothing is lost, since ingest catches up.**
  That fails once the harness has deleted the transcript.
- **Drop capture off.** The principal then has no way to stop recording
  but to remove ParleyInn, which leaves no record of the gap.
- **Keep one audit entry for each case.** One large transcript can then
  fill the audit log and hide a failure among its redactions.

## Consequences

- I1 promises less than before, so the SRS moves to a new major version,
  4.0-draft.
- ADM-02 can name what is not recorded while capture is off as I1's
  exception. Its own words change in a change of their own.
- No requirement changes here. OPS-01 still asks for an audit entry for
  each operation. A change that groups entries changes OPS-01, its
  scenario and the code. The domain model's Counter allows it from now.
- A counter counts audit entries today, the one for omitted pins among
  them. That change must make a counter rise by the number an entry
  gives.
- LANE-38's "counting and auditing each redaction" allows a counted entry
  once OPS-01 does.
