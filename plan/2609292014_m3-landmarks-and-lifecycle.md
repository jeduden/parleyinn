---
id: 2609292014
title: "M3: landmarks and lifecycle"
status: "🔳"
summary: >-
  Structural landmarks with tiered roll-up, backup and restore,
  purge with tombstones, and a rebuild identical in content.
milestone-order: 3
model: opus
depends-on: [2609292013, 2610031222]
phases:
  - n: 1
    title: "Purge by run, writer, time window and provenance"
    status: "✅"
  - n: 2
    title: "Purge by room and author"
    status: "✅"
  - n: 3
    title: "Purge erases every copy"
    status: "🔲"
  - n: 4
    title: "Spans"
    status: "🔳"
  - n: 5
    title: "Sanitized landmarks"
    status: "🔲"
  - n: 6
    title: "Tiered roll-up"
    status: "🔲"
  - n: 7
    title: "The landmark index in the restore block"
    status: "🔲"
  - n: 8
    title: "Refused segments are recorded"
    status: "✅"
  - n: 9
    title: "Merge closed segments"
    status: "✅"
  - n: 10
    title: "Backup create, verify and reinstate"
    status: "🔳"
  - n: 11
    title: "Backup restore keeps every later removal"
    status: "🔲"
  - n: 12
    title: "Uninstall offers purge"
    status: "🔲"
  - n: 13
    title: "Rebuild and the crash test"
    status: "🔲"
  - n: 14
    title: "Exit: recall at 10 compactions"
    status: "🔲"
---
# M3: landmarks and lifecycle

## Goal

Give Claude a short, clean index of every span. Give operators backup
and purge. Rebuild must reproduce all derived state exactly.

## Context

Milestone M3. Its scope is [§12.2](../docs/srs/12-delivery-plan.md)'s:
LMK P0, ADM-06 to ADM-08 and SEC-14; the 2.0 changes to ADM-02 and
ADM-05 to ADM-08; ADM-14, REC-21, REC-25, SEC-31 and PEER-10's local
scan; PRV-09's refusal of a backup restore's events; and three rows M1
left: ADM-09's landmark row, ENG-06's migration kills and SEC-08's
`parinn purge --run` row. LMK-06 is P2 and out.

### Rows M3 cannot close whole

Reading the scenarios against the milestone order, these rows reach past
M3. Each lands in part, its scenario stays `@pending`, and a phase that
finds another one raises it.

| Row     | What waits                                          | For    |
| ------- | --------------------------------------------------- | ------ |
| LMK-04  | the flagged event (flags come with PRV-07)          | M5     |
| PRV-09  | a peer's events                                     | M8     |
| PEER-10 | the `equivocated` mark and the check between peers  | M7, M8 |
| ADM-05  | the migration row: no migration exists before 1.0.0 | 1.0.0  |
| ENG-06  | the migration kills, for the same reason            | 1.0.0  |

Three more may not close: ADM-06's confirm of a `minted anew` (confirms
are M7's), ADM-07's range received from a peer (M8's) and ADM-14's
`--principal` (grouping seats by principal is PRV-10, M7's). Phase 11
settles each.

## Tasks

1. Purge with tombstones, secure delete and every copy erased: phases 1
   to 3
2. Spans, sanitized landmarks, tiered roll-up and the landmark index:
   phases 4 to 7
3. Refused and merged segments: phases 8 and 9
4. Backup and restore: phases 10 and 11
5. Uninstall, rebuild, the crash test and the exit: phases 12 to 14

M3 freezes three §12.3 targets: LMK-03's field length, LMK-05's tier
size and REC-25's segments per day. The phase that builds each one freezes
it, with its evidence, and removes its † and its §12.3 row.

## Execution

"Needs" names phases of this plan that merge first. Phases 1, 4, 8 and 9
need none, so they can run side by side. The plan's `depends-on` still
names M2 and the sandboxing plan: M3 closes after them. Of their open
work, only phase 4's join row was found to need any. A phase that changes
a stored format follows the rules of the
[post-quantum](2612220753_post-quantum-format-break/plan.md) and
[MessagePack](2612220757_messagepack-record-encoding/plan.md) plans.

| Phase | Model  | Needs                                           | Gate                                                                                            |
| ----- | ------ | ----------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| 1     | opus   | none                                            | `@SEC-08` and `@SEC-14` pass under cucumber                                                     |
| 2     | opus   | 1                                               | A named end-to-end test: room state and the key set are unchanged by a room purge               |
| 3     | opus   | 1                                               | Named end-to-end tests: no canary token remains, and a killed purge finishes                    |
| 4     | opus   | none; the join row needs M2's `parinn run join` | `@LMK-01` passes under cucumber                                                                 |
| 5     | opus   | 4                                               | `@LMK-02` and `@LMK-03` pass; LMK-04's quarantine steps pass                                    |
| 6     | opus   | 5                                               | `@LMK-05` and `@ADM-09` pass under cucumber                                                     |
| 7     | opus   | 6                                               | `@INJ-02` passes under cucumber; the golden files match                                         |
| 8     | sonnet | none                                            | `@REC-21` passes under cucumber; ADM-05's refusal rows and PEER-10's `parinn verify` steps pass |
| 9     | sonnet | none                                            | `@REC-25` passes under cucumber                                                                 |
| 10    | opus   | 8                                               | Named end-to-end tests: a round trip recalls every event identically, and no key is in the copy |
| 11    | opus   | 2, 3, 10                                        | `@SEC-31`, `@ADM-06`, `@ADM-07` and `@ADM-14` pass, or each step that cannot is raised          |
| 12    | sonnet | 2                                               | `@ADM-02` passes under cucumber                                                                 |
| 13    | opus   | 6, 11                                           | `@ADM-08` passes under cucumber; the nightly crash job verifies after each kill                 |
| 14    | opus   | 1 to 13                                         | The recall target of §11.1 is met and recorded                                                  |

## Phase 1: Purge by run, writer, time window and provenance

`parinn purge` takes the run, writer, `--before` and `--provenance`
scopes. Vacuum leaves nothing in freed storage, and the correlation
index loses the purged entries. ADM-07 in part, SEC-14, SEC-08's `parinn
purge --run` row.

Done: `@SEC-08` and `@SEC-14` run and pass. ParleyInn keeps no
correlation index, so SEC-08's row holds by there being none. `--before`
dates an event by its transcript timestamp, as quarantine's `--since`
does, and keeps and counts the undated. A run scope takes that run's
writers alone, not its subagent runs'. A scope other than a range keeps
the events of kinds a purge keeps, and names, audits and counts them.

## Phase 2: Purge by room and author

The room and author scopes. A tombstone keeps the structural fields,
provenance and recorder of each purged act and key set event, so room
state and the key set derive as before. ADM-07 in part.

Done: `a_room_purge_leaves_room_state_and_the_key_set_as_they_were`
passes. A room and an author scope erase principal acts and keep their
structural fields and provenance; an accepted configuration keeps its
settings but each configuration pin's text. The record keeps no
recorder of an event, so no tombstone holds one. The other scopes and
retention still keep principal acts; phase 11 settles that with the
rest of ADM-07. A create room act holds no text and stays in place.
`--author` takes a seat's own writer, not the ingest seat beside it,
as quarantine's does.

## Phase 3: Purge erases every copy

Copies found by address or commitment (recall results, payloads, index
entries), prompt commitments, the purge receipt's residue, and a killed
purge finished by the next command. SEC-31 in part; its backup clauses
are phase 11's.

## Phase 4: Spans

Split each run into spans and record the run's end. `parinn landmark
list`. LMK-01.

Landed: spans, run ends and the list. `@LMK-01` stays `@pending`: its
join step needs M2's `parinn run join`. The gate refuses steps no running
row uses, so none is bound yet; `e2e_landmark` and unit tests in the
`ingest` and `parinn` crates check what the other steps say until then.
The envelope and limits of `landmark_list` come with phase 5.

- What ends a subagent's run is read from the record's structure alone,
  never from a transcript timestamp (REC-12). The last tool result
  naming its agent id decides: a report ends the run, and otherwise the
  last background-end line naming that result's call does, once no call
  of the run, or of a run it waits for, still runs in the background and
  the last turn of each is over. Of two calls that each report or start
  one agent id, none decides unless a later call continued it. Whether a
  harness session has ended is read from the hook order of its start and
  end observations (REC-28).
- A typed line the record does not classify `user`, such as a nested
  harness session's, and a subagent's delegated task each start a span
  named `turn`, never a user turn (PRV-15).
- The list shows the spans of every run recorded under this node's device
  key or one it replaced (REC-24), how many quarantined events each
  contains and how many lines a purge erased. A span with a quarantined
  event shows its run only as a hash (SEC-12).
- To record run ends, the MCP server reads the logs of its own harness
  sessions' runs and of the device seats, each event once. It records a
  run end once two passes over the transcripts in a row find the very
  same one, so a subagent's last lines are in even when they are read
  after its report. The first pass that fails to read a transcript does
  not count.
- A line's event past its source's first transcript generation says which
  it is of (§8.2), so a run's lines keep their order when another writer
  reads on in a rewritten transcript (REC-07).
- LANE-14 now lists the tool call that supplied a turn's input.

Left for later phases:

- The list derives its spans on every call, reading the device seat's log
  and each own run's twice, and asks the store about each event while
  anything is quarantined, so phase 5's `landmark_list` needs them kept,
  not re-derived per call. No requirement sets it a budget yet.
- Each line's marks are parsed from its text on every read; the ingest
  benchmark does not measure it yet (NFR-04). Whether a background-end
  line is interim is read by walking the runs below its run each time
  one of them changes.
- The first look for run ends of a resumed harness session reads its runs'
  logs whole, and each look reads the list of every ingested run, as each
  ingest does. The look an MCP server makes as it stops has no deadline.
- A writer whose lines name no harness session holds no span.
- A subagent that ends while its parent is in the middle of a turn gets no
  background-end line: the harness tells the parent in an attachment line,
  from which REC-28 records no completion event. Its run ends only with
  its harness session, as does one that held a call run in the background
  and stopped in the middle of a turn.
- A run end recorded before the final background-end line is written
  names the last one written before it, and keeps naming it unless the
  run gains an event: a second run end then follows, as when a stop hook
  of the harness makes the run go on past its turn end.
- A transcript that goes on failing to read holds no run end back. Its
  run's end then names an earlier event than the run's last, and lines
  read later are closed only by a later end.
- A purged line says nothing of other lines either. Without the turn end
  of a subagent that held a call run in the background, no span of its
  parent's run starts at its end; without its final background-end line,
  one starts at an earlier one; without the line that makes an `Agent`
  call, none starts at the report.
- When the last span of a run closes whose end no MCP server recorded is
  open (OQ-50).

## Phase 5: Sanitized landmarks

One landmark per closed span, structural fields only, sanitized;
quarantined events count but give no text; the `landmark_list` tool.
LMK-02 to LMK-04. Freezes LMK-03's field length.

## Phase 6: Tiered roll-up

Roll landmarks into tiers bounded to O(k log n) blocks, and have `parinn
verify` check the landmark index. LMK-05, ADM-09's landmark row. Freezes
the tier size.

## Phase 7: The landmark index in the restore block

A fresh start returns the landmark index when
`restore_block.landmarks_on_start` is on, and a restore block after
compaction carries it. INJ-02, which M2 left open for it, and INJ-01's
index.

## Phase 8: Refused segments are recorded

A segment of an unsupported version is refused, audited, recorded once
and left unchanged, and `parinn verify` reports a second event at one
(writer, seq). REC-21, PEER-10 in part, ADM-05's refusals.

Done: `@REC-21` passes under cucumber. Unit tests prove the rest. Every
command that opens a store of a newer or older schema version, and every
hook handler, refuses it, audits and counts that, and leaves it unchanged.
`parinn verify` reports a refused second event at one (writer, seq) as
`refused` and marks no writer. Nothing brings a second history in before
phase 10's restore, so recording that refusal as an event (REC-21) moved
there. `@ADM-05` and `@PEER-10` stay `@pending`, waiting as the rows above
say.

## Phase 9: Merge closed segments

A writer keeps at most 48 segments a day, merged outside every hook
budget, with no address, commitment or chain head changed. REC-25, and
freezes the 48.

Done: `parinn ingest` and the MCP server's live ingest merge each writer's
adjacent closed segments into one, so a writer holds far fewer than 48.
`@REC-25` passes under cucumber.

## Phase 10: Backup create, verify and reinstate

`parinn backup create` without keys, and `parinn backup restore` as a
widening principal act that verifies the copy, then reinstates it as
received events. It refuses a claimed writer of this node and a second
event at one seq, each recorded as a segment refusal event (REC-21).
ADM-06 in part, PRV-09's and PEER-10's restore refusals, SEC-10's backup
clause, VIEW-09 in part.

So far `parinn backup create DIR` has landed. It writes the store, its
search index and payloads included, and the audit log into a new
directory. None of the home's keys goes with them. It checks the copy
as `parinn verify` does. Named end-to-end tests compare every event and
look for keys (SEC-10's and PRV-08's backup clauses). A purge lists each
backup the audit log records, as it erases nothing from one (SEC-31's
list clause). At a terminal, the principal's search and expand read any
room this node holds, as a room the backup restore reinstates will be
one (VIEW-09 in part, RCL-08). Another node's log replaces no key of
this node's from a room of its own (REC-24 in part). A second event at
one seq refused again is audited and counted again (REC-21). Still open
are the structural backup event PRV-01 names, `parinn backup restore`,
the round trip and both restore refusals.

## Phase 11: Backup restore keeps every later removal

Reapply purges, quarantines, unpins and tightenings, start new seats and
writers, keep the copy's audit log read-only and record the arrival and
`minted anew` events. ADM-06, the rest of ADM-07 and SEC-31, ADM-14.

## Phase 12: Uninstall offers purge

`parinn uninstall` lists every artifact and offers purge as the only
removal of the store's content. ADM-02.

## Phase 13: Rebuild and the crash test

`parinn rebuild` finishes a pending purge, then reproduces every derived
artifact, landmarks included, whatever the arrival order. ADM-08, and
ENG-06's purge and rebuild kills.

## Phase 14: Exit: recall at 10 compactions

`parinn-eval` measures recall at 10 compactions and compares rebuild
digests on every evaluation store.

## Acceptance Criteria

- [ ] Every scenario in scope passes; none of them is still @pending,
  but the rows listed above as waiting
- [ ] Recall target met at 10 compactions
- [ ] Rebuild is identical in content on every evaluation store
