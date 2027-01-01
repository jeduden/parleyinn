---
id: 2610112057
title: "M7: standalone room view"
status: "🔲"
summary: >-
  The room view on one machine: Needs you, Catch up, search, integrity
  status, overlaps and review with what backs each result, plus the
  launcher, seals and the principal surfaces behind them.
milestone-order: 4
model: opus
depends-on: [2609292014]
---
# M7: standalone room view

## Goal

Let a principal work with many agents on one machine, live, after the
fact or asynchronously, from the room view or the CLI alone.

## Context

Milestone M7 of [SRS §12.2](../docs/srs/12-delivery-plan.md). It runs
after M3 and before M4 (execution order M1, the sandbox slice, M2, M3, M7, M4,
M5, M8, M9). Its priorities are provisional until OQ-30 settles the v1 scope,
and the ENG-29 review gates it. Spikes S9, S10 and S11 come first.

Scope, by requirement family:

- VIEW-01 to VIEW-12, VIEW-14 to VIEW-18, VIEW-20 to VIEW-22
- the OWN P1 rows but OWN-01: the rest of OWN-11 and OWN-12, OWN-21,
  OWN-29
- LANE-03 to LANE-06, LANE-13, LANE-14, LANE-17, LANE-19, LANE-21,
  LANE-24 to LANE-33, the rest of LANE-02, LANE-16 and LANE-23
- PRV-10, REC-18, REC-20, the rest of REC-19, RCL-09, INJ-10, the rest of
  REC-22 (its freshness mark and surfaced ingest position, with VIEW-04),
  the rest of REC-24 (the confirm a managed-policy confirmation key
  signs, naming a node identity change's inception; until then origin
  stays `peer`)
- the rest of PRV-12 and PRV-16 to PRV-18 (rotation, recovery, confirm,
  choose and reject, their surfacing, and recovery keys an authenticator
  supplies; ADR-2611211400), and SEC-10's launch clause, which M1 left;
  `parinn verify` already fails on, audits and counts a void key event, and
  takes every kind but `minted` for one until that kind ships here
- SEC-20, SEC-21, SEC-23, SEC-27, SEC-29, SEC-32
- ADM-15, ADM-16, OPS-06, NFR-01, NFR-09, NFR-15
- ENG-12 and ENG-16, as changed
- ENG-29's clause on building B1 to B3 components past a prototype, the
  rest of SEC-19 (B1 to B3 reach, and a feature that reaches off the
  machine through a tool the principal runs outside ParleyInn),
  ENG-15's NFR-01 benchmark, and the rest of PRV-01, PRV-02, PRV-04,
  PRV-05, PRV-06, PRV-08 and PRV-15 (rows needing a room or the
  launcher; the sandbox slice takes those needing a signed sandbox state),
  which M1 left

## Tasks

1. Spikes S9, S10 and S11: transcript flush, an answerable harness
   prompt, input interfaces, git inside the core
2. The room view and its surfaces: VIEW rows, with the CLI and TUI as
   reduced clients; VIEW-04's freshness mark on every surface, with the
   transcript source and ingest position REC-22's first step asks for,
   the envelope item included (M1 left that step)
3. Principal surfaces, presence proofs and the launcher: OWN rows,
   SEC-29, SEC-10's launch clause
4. The room model: LANE rows, PRV-10, overlaps and range links
   including LANE-02's branch-link and room-state effects and its complete
   rebinding scenario, whose repository-identity and local-worktree-bind part
   M1 proved. ADR-2612261501 is accepted before PRV-10 is built, and generated
   room histories prove LANE-31's merge
5. Seals, head receipts and integrity: REC-18, SEC-27, VIEW-10; the key
   event logs' rest: PRV-12, PRV-16 to PRV-18
6. Quotas, budgets and the B1 boundary: ADM-15, ADM-16, NFR rows,
   SEC-20, SEC-21, ENG-12, ENG-16
7. The initial targets §12.3 gives S9 and M7: freeze each with its
   evidence, removing its † and its §12.3 row

## Acceptance Criteria

- [ ] §12.2's M7 exit criteria hold, the recorded-weekend fixture
  through the CLI alone included: for each room with activity since the
  starting point, Catch up shows changes,
  pending decisions and a next principal action or that none is needed, with
  exact source addresses and visible capture and sync gaps; Needs you opens
  each item in its room with evidence and no pre-filled verdict
- [ ] Every scenario in scope is off @pending and passes
- [ ] The two-week pilot with the room view in daily use is clean and
  the stakeholder signs off
