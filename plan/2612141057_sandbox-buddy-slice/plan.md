---
id: 2612141057
title: "Sandbox slice: ParleyInn beside the agent in its own sandbox"
status: "🔳"
summary: >-
  ParleyInn installed and recording inside whichever sandbox an agent
  runs in, a review run there, and the record carried out to the
  principal's home.
model: opus
depends-on: [2609292012]
---
# Sandbox slice: ParleyInn beside the agent in its own sandbox

## Goal

ParleyInn runs next to an agent inside the agent's own sandbox, whichever
sandbox it is, records the run there, and the principal brings that record
home. The review of a change runs in such a sandbox the same way.

## Context

The stakeholder's ruling of 13 December 2026: ParleyInn buddies with an
agent inside its sandbox, and reviews run there. The core opens no
network and starts no extra program (I4). So recording, recall, pins and
restore need nothing from a sandbox. Trust does not hold in a sandbox
that shares an OS user. The in-sandbox node never signs a sandbox label,
and widening acts come from outside it. The audit thread's PR rules
that on OQ-40 and OWN-22; this plan takes the work that follows it.

Searched and not reused: the launcher (M7). It becomes an optional
label, not a prerequisite. Also the peer network (M8). The slice does
not need it while the record leaves by a carried bundle.

Each requirement below moves earlier only on the stakeholder's ruling
and its ENG-29 ADR:

- SEC-26's export, now M5 for trusted-only content and M9 for bundles.
- REC-23's import, now P2 in M9.
- The foreign-room model, now M7, so an imported record stays attributed
  to its in-sandbox writer and untrusted (I8).
- PEER-10's fork refusal, now M8, only as far as an imported writer log
  that forks must be refused.

## Order

The slice runs now, ahead of M2's remaining phases. It needs only what
has merged: M1's record and recall, and M2's pins, restore and
`parinn install`. M2's plugin bundle, doctor and PIN-04 follow it, then
M3, then M7. Plan 2610031222's survey runs beside the slice and does
not gate it.

## Tasks

1. Run `parinn install --yes` and the hooks in a sandbox with a home the
   run keeps, and prove record and restore there
2. Carry the record out as a bundle and import it into the principal's
   home as another node's record, untrusted (SEC-26, REC-23)
3. Run `scripts/review-local.sh` in a sandbox, with the login the person
   supplies, and record the run in the sandbox home
4. Rule on each pulled-forward requirement with its ENG-29 record

## Execution

Phase 1 is the proving slice: record and restore in one named sandbox.

| Phase | Model | Gate                                                               |
| ----- | ----- | ------------------------------------------------------------------ |
| 1     | opus  | a run in a sandbox records, and a restore block follows compaction |

## Phases

<?catalog
glob:
  - "phase-*.md"
  - "phase-*.result.md"
sort: numeric:n
header: |

  | # | Status | Phase |
  |---|--------|-------|
row-expr: |
  [if result {
    "|  | ↳ | \(summary) |"
  }, if !result {
    "| \(n) | \(status) | [\(title)](phase-\(n).md) |"
  }][0]
footer: |

?>

| #   | Status | Phase                                                                                                                                                                                                                                                                                  |
| --- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | ✅     | [A run in a sandbox records and restores](phase-1.md)                                                                                                                                                                                                                                  |
|     | ↳      | In a cloud container the built parinn records in an owner-only home and the restore block after compaction carries the pin. The harness had no Claude login, so the compaction was a hook input fed by hand. A fresh home also counts two false path_outside_allowed_roots rejections. |
<?/catalog?>

## Acceptance Criteria

- [ ] A run in a sandbox is recorded there and restored after compaction
- [ ] The record imports into the principal's home as untrusted
- [ ] A review runs in a sandbox and its run is recorded
- [ ] Each pulled-forward requirement lands with its ENG-29 ADR
