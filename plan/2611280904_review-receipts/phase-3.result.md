---
n: 3
title: "The GitHub action, the first release and its pin"
status: "✅"
result: true
summary: >-
  parinn v0.1.0 shipped with the result receipt action signed and
  attested, mise.lock locks it, and the Result receipt workflow
  accepted the first receipt this repository's editing node posted on a
  pull request. It reports beside CI and decides nothing; every check
  is still a gap.
---
# Phase 3 handoff

## Done

- The action and its archive's provenance (#202), the release
  preflight's confinement (#208), v0.1.0 published and verified, its
  pin and the Result receipt workflow (#210), and the reporting-only
  exception and key deviation written down (#211).

## Verified

- The release run's verify job passed for every binary and the action
  archive.
- The Result receipt workflow accepted the receipt on #211's head,
  after it verified v0.1.0's provenance.

## Next

- Phase 4 of the plan, and the stakeholder's ruling on ENG-21 and
  acceptance of ADR-2611290100 before receipts decide anything.
- Token keys, so an ephemeral node's receipt needs no new key list.
