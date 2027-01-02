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
landed outside the phases and closes `@SEC-11`. Phase 15 takes the part of
LANE-35 the own-principal join needs, and phase 18 that join for a main
agent's run, with the rooms of PIN-10 and INJ-05's rule for pins. Phase 19
adds the joins of its subagents, under that run's.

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
| 14    | sonnet | A named end-to-end test: a block over its limit is audited and counted       |
| 15    | sonnet | A named end-to-end test: a created room's pin reaches no restore block       |
| 16    | opus   | `@PIN-06` passes under cucumber                                              |
| 17    | opus   | A named end-to-end test: a quarantined pin leaves the restore block          |
| 18    | opus   | Named end-to-end tests: a joined room's pin restores, or is named            |
| 19    | opus   | A named end-to-end test: one ask seats a run and its subagents               |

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

| #   | Status | Phase                                                                                                                                                                                                              |
| --- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | ✅     | [Proving slice: a pin only a principal creates, a candidate never](phase-1.md)                                                                                                                                     |
| 2   | ✅     | [A pin candidate an agent proposes never restores](phase-2.md)                                                                                                                                                     |
| 3   | ✅     | [A pin survives one compaction in the restore block](phase-3.md)                                                                                                                                                   |
| 4   | ✅     | [A configuration pin restores once accepted](phase-4.md)                                                                                                                                                           |
| 5   | ✅     | [Install shows its diff and never writes managed settings](phase-5.md)                                                                                                                                             |
| 6   | ✅     | [Uninstall turns capture off first and offers every artifact](phase-6.md)                                                                                                                                          |
| 7   | ✅     | [The plugin registers the hooks and the MCP server](phase-7.md)                                                                                                                                                    |
| 8   | ✅     | [The builder takes trusted text, and the block ends with the recall hint](phase-8.md)                                                                                                                              |
| 9   | ✅     | [Doctor shows each change before it makes a home owner-only](phase-9.md)                                                                                                                                           |
| 10  | ✅     | [A restore block on a fresh start and on a prompt](phase-10.md)                                                                                                                                                    |
| 11  | ✅     | [An edit adds a pin version and keeps every earlier one](phase-11.md)                                                                                                                                              |
| 12  | ✅     | [Doctor reports the executable each installed command resolves to](phase-12.md)                                                                                                                                    |
| 13  | ✅     | [Pins over the pin budget are omitted whole and named](phase-13.md)                                                                                                                                                |
| 14  | ✅     | [A block over the restore block limit is audited and counted](phase-14.md)                                                                                                                                         |
| 15  | ✅     | [A principal creates a room and pins in it](phase-15.md)                                                                                                                                                           |
|     | ↳      | `parinn room create` creates a room through a new device seat, `parinn verify` shows a void create room act, and a pin in a created room reaches no restore block; `@LANE-35` stays `@pending`.                    |
| 16  | ✅     | [The owner sets a room's intent, and it restores](phase-16.md)                                                                                                                                                     |
| 17  | ✅     | [A quarantined pin version leaves the restore block](phase-17.md)                                                                                                                                                  |
| 18  | ✅     | [A run joins a room at its principal's ask, and the room's pins restore to it](phase-18.md)                                                                                                                        |
|     | ↳      | `parinn run join` records the ask and the run's MCP server its join; a restore block holds a joined room's pins, or names them after an ambiguous compaction; `@PIN-10`, `@INJ-05` and `@LANE-23` stay `@pending`. |
| 19  | ✅     | [A subagent joins the rooms of its harness session's main run](phase-19.md)                                                                                                                                        |
|     | ↳      | One ask seats a run and the subagents its MCP server holds run-seat keys of, later ones at their start; `parinn run join` lists each; a compaction then holds the room's pins; the scenarios stay `@pending`.      |
<?/catalog?>

## Still pending

The phases above are done, and eight P0 scenarios of the scope are still
`@pending`. None can leave it until the work in its row lands.

| Scenario | What blocks it                                                                                                                       |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `PIN-03` | OQ-56, for the size bound, and REC-02's last step                                                                                    |
| `PIN-08` | REC-02's last step: a room only an earlier run had a seat in                                                                         |
| `PIN-10` | an agent's `room_create` (LANE-35), REC-02's last step, the statement of other pins, and the key states of PRV-10, PRV-16 and PRV-18 |
| `INJ-01` | M3's landmark index (phase 7) and PIN-10's statement                                                                                 |
| `INJ-02` | M3's landmark index, for `restore_block.landmarks_on_start`                                                                          |
| `INJ-05` | an ambiguity's end, by signed sandbox states (OQ-40); the landmark index                                                             |
| `INJ-07` | M3's landmark index                                                                                                                  |
| `INJ-08` | a structural field that holds a path, which M3's landmarks bring                                                                     |

M2's scope in §12.2 holds LANE-23's own-principal join, which phases 18 and
19 build. No phase above builds REC-02's last step, which gives a later run of
an agent the pins of the rooms its earlier runs joined.

`pin_list` (RCL-01) returns the calling run's own pins and pin candidates. The
pins of a room it names come with LANE-27, in M7, and it answers none until then.

INJ-05's rule for pins landed with that join. Once M3's phase 7 adds the
landmark index, an ambiguous compaction leaves it out in the same change.

No restore block golden file and no constraint-survival measurement exist yet,
so the second and third criteria below are open too.

## Evidence for the §12.3 limits

Measured on 23 December 2026 with `pin_lines`, `block` and the §8.4 estimator,
on English pins of one length each, at the default pin budget.

| Pin length (characters) | Pins the 1,000-token budget holds |
| ----------------------- | --------------------------------- |
| 70                      | 24                                |
| 132 (S8's mean)         | 14                                |
| 300                     | 6                                 |
| 1,000                   | 1                                 |

- PIN-03: 1,000 characters estimate at 501 model tokens in English, 1,194 in
  Korean, 1,547 in Chinese and 4,075 in emoji, as S8 found. It stays unfrozen
  until OQ-56 is answered.
- INJ-07: each omitted pin's line adds about 143 characters and 150 estimated
  tokens. The block passes 2,000 estimated tokens at about 6 to 10 omitted
  pins, all of it text PIN-08 makes it carry.
- Claude Code caps a hook's `additionalContext` at 10,000 characters and, over
  it, gives the model a file path and the first 2,000 characters
  ([hooks reference](https://code.claude.com/docs/en/hooks), read the same day,
  not yet recorded from a run). The block passes that at about 55 to 65 omitted
  pins, so pins and omission lines past the preview would not reach the model
  (I3). No requirement bounds the block's characters.

PIN-08's budget and INJ-07's limit freeze together once OQ-56 is answered. The
2,000 also needs M3's landmark index to be measured against.

## Acceptance Criteria

- [ ] Every scenario in scope passes; none of them is still @pending
- [ ] The constraint-survival target of §11.1 is met
- [ ] Golden files for the restore block are stable (ENG-10)
- [ ] Install then uninstall round-trips the configuration exactly
