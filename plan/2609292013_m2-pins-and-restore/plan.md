---
id: 2609292013
title: "M2: pins and restore"
status: "🔳"
summary: >-
  Verbatim pins and the deterministic, TrustedText-only restore
  block after compaction, plus plugin install.
milestone-order: 2
model: opus
depends-on: [2609292012, 2609292006]
---
# M2: pins and restore

## Goal

Re-inject pinned constraints verbatim after every compaction through a
byte-deterministic restore block that untrusted content can never reach.

## Context

Milestone M2. Scope: PIN P0, INJ P0, ADM-01 to ADM-03, ADM-10, ADM-17 and
SEC-11, and the last step of REC-02, which M1 leaves `@pending`: a later
run of an agent reaches the agent's rooms through the `rooms` recall scope
and its restore blocks, holding no seat, add or role there until it joins
under LANE-23.

## Tasks

1. Pins as operator events, immutable, budgeted: PIN-01 to PIN-04,
   PIN-06, PIN-08
2. The TrustedText type and the restore builder: INJ-01 to INJ-09,
   SEC-07; REC-02's last step, bound with the own-principal join
3. Project config may only tighten: SEC-11
4. Plugin distribution, install and uninstall, read-only doctor, and
   installed commands free of secrets and home paths: ADM-01 to ADM-03,
   ADM-10, ADM-17
5. M2's initial targets (§12.3): answer OQ-56, then freeze PIN-03's
   pin size, PIN-08's pin budget and INJ-07's restore block limit,
   each with its evidence, removing its † and its §12.3 row

## Execution

Phase 1 fixes the test approach. Phases 2 and 3 are declared up front
and follow it in order. Phase 4 takes the last row of PIN-01. Phase 3
builds the pin part of INJ-01's block and phase 8 its recall hint; the
statement of other pins and the landmark index stay open. Task 3 (SEC-11)
landed outside the phases and closes `@SEC-11`. Phase 14 takes the part of
LANE-35 the own-principal join needs.

| Phase | Model  | Gate                                                                         |
| ----- | ------ | ---------------------------------------------------------------------------- |
| 1     | opus   | `@PIN-01` passes under cucumber, stamp and capability rows included          |
| 2     | opus   | `@PIN-02` passes under cucumber                                              |
| 3     | opus   | A named end-to-end test: a pin survives one compaction in the restore block  |
| 4     | opus   | `@PIN-01` passes with no row pending, a configuration pin included           |
| 5     | opus   | `@ADM-03` passes under cucumber; `parinn install` shows its diff             |
| 6     | opus   | `parinn uninstall` records capture off first; its unit tests pass            |
| 7     | opus   | `@ADM-01` passes under cucumber                                              |
| 8     | opus   | `@INJ-03`, `@INJ-06` and `@INJ-09` pass under cucumber                       |
| 9     | opus   | `@ADM-10` passes under cucumber                                              |
| 10    | opus   | `@INJ-04` passes under cucumber                                              |
| 11    | sonnet | `@PIN-04` passes under cucumber                                              |
| 12    | opus   | `@ADM-17` passes under cucumber                                              |
| 13    | opus   | A named end-to-end test: pins over the budget are omitted, named and counted |
| 14    | sonnet | A named end-to-end test: a created room's pin reaches no restore block       |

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

| #   | Status | Phase                                                                                                                                                                                           |
| --- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | ✅     | [Proving slice: a pin only a principal creates, a candidate never](phase-1.md)                                                                                                                  |
| 2   | ✅     | [A pin candidate an agent proposes never restores](phase-2.md)                                                                                                                                  |
| 3   | ✅     | [A pin survives one compaction in the restore block](phase-3.md)                                                                                                                                |
| 4   | ✅     | [A configuration pin restores once accepted](phase-4.md)                                                                                                                                        |
| 5   | ✅     | [Install shows its diff and never writes managed settings](phase-5.md)                                                                                                                          |
| 6   | ✅     | [Uninstall turns capture off first and offers every artifact](phase-6.md)                                                                                                                       |
| 7   | ✅     | [The plugin registers the hooks and the MCP server](phase-7.md)                                                                                                                                 |
| 8   | ✅     | [The builder takes trusted text, and the block ends with the recall hint](phase-8.md)                                                                                                           |
| 9   | ✅     | [Doctor shows each change before it makes a home owner-only](phase-9.md)                                                                                                                        |
| 10  | ✅     | [A restore block on a fresh start and on a prompt](phase-10.md)                                                                                                                                 |
| 11  | ✅     | [An edit adds a pin version and keeps every earlier one](phase-11.md)                                                                                                                           |
| 12  | ✅     | [Doctor reports the executable each installed command resolves to](phase-12.md)                                                                                                                 |
| 13  | ✅     | [Pins over the pin budget are omitted whole and named](phase-13.md)                                                                                                                             |
| 14  | ✅     | [A principal creates a room and pins in it](phase-14.md)                                                                                                                                        |
|     | ↳      | `parinn room create` creates a room through a new device seat, `parinn verify` shows a void create room act, and a pin in a created room reaches no restore block; `@LANE-35` stays `@pending`. |
<?/catalog?>

## Acceptance Criteria

- [ ] Every scenario in scope passes; none of them is still @pending
- [ ] The constraint-survival target of §11.1 is met
- [ ] Golden files for the restore block are stable (ENG-10)
- [ ] Install then uninstall round-trips the configuration exactly
