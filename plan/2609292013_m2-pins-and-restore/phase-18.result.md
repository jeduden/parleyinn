---
n: 18
title: "A run joins a room at its principal's ask, and the room's pins restore to it"
status: "✅"
result: true
summary: >-
  `parinn run join` records the ask and the run's MCP server its join; a
  restore block holds a joined room's pins, or names them after an
  ambiguous compaction; `@PIN-10`, `@INJ-05` and `@LANE-23` stay `@pending`.
---
## Handoff

### Done

- `parinn run join <run> <room>` (§9.5) records the ask at a terminal and says
  it covers the branches the room names later. It refuses a subagent's run, and
  one with no run seat whose key a running MCP server holds, which the server's
  start marker now names. Each refusal, and a wait with no join, is audited and
  counted.
- The run's MCP server records the join request, the join and the seat's
  certificate record together (LANE-23), at the payload threshold the settings
  set (REC-09). A run's seats derive from the record, and a join no ask covers
  adds no seat.
- `room_join_request` gives the seat id, or is refused, audited and counted as
  `join_refused`. Recall reaches the rooms a run joined (RCL-05), and is refused
  and counted when a join cannot be read (I6).
- A restore block names the run's rooms and holds their pins (PIN-10). After a
  compaction it holds those that qualify for every candidate run, that of a
  subagent ingest has not recorded included, and names and counts the others,
  as `restore_run_ambiguous` (INJ-05).
- A quarantine's selector reaches the pin versions of each room this node has a
  device seat in, not of the personal one alone, and `parinn pin list` and
  `parinn quarantine` say so (PIN-10, SEC-12).
  A cut one names the newest version it had seen of the pins it matches in each
  other room, as no event cites the chain head of a writer in another room.
- `parinn purge --run`, `parinn quarantine add --run` and a backup restore's
  check of quarantined runs reach the seats a run joined with (I5).
- A join that does not read has its room's pins named, never held (I3); one on
  no ask, or of a seat this node's device key did not certify, adds no room
  (I8). A restore block's build counts each, and every recall of a run the
  latter (`recall_join_left_out`); pins that name no room id and subagents that
  cannot be listed count too (I6). No join closes a residual risk unless it
  reads as one of a run held here. A purged act without its tombstone fails what
  derives from it (I5).
- A cut quarantine whose named versions are missing or do not read counts as
  having seen every version, and is counted.
- `e2e_room` proves the join, the restore and the ambiguous compaction on the
  built core.

### Next

- A subagent's join under its parent's. The stakeholder ruled that a run's join
  also joins the subagents it already started, which the command lists. The
  domain model's Subagent and Join entries change first, then LANE-23, and
  INJ-05's scenario, which seats a subagent in a room its parent has no seat in.
  Until it ships, once the harness has started a subagent in a harness session,
  the restore block after a compaction names a joined room's pins and holds none
  of them.
- Blocker: `@PIN-03` and `@PIN-08` cannot leave `@pending` before REC-02's
  restore-block step, which fills `RunRooms::earlier`, the rooms of an agent's
  earlier runs.
- A widening quarantine whose selector does not read keeps every pin version out
  of a restore block until it is released by its act's address (SEC-12, I5). A
  cut one then excludes nothing there. Recall answers as if neither was there,
  as SEC-12 does not say what it does. Each is counted when a restore block is
  built (I6).
- `parinn verify` shows no join that names no ask of this node's principal.
- Room acts are not signed with the seat key yet, as LANE-24 ships in M7:
  `@LANE-23` stays `@pending` for it. The seat a run joins with is certified by
  this node's device key. A room's pins restore as this node's own `operator`
  events, a trusted source of I2, written from a device seat its own device key
  certified (PIN-10); no other principal's seat can be in the room before
  PRV-10.
- OQ-62, before M7: LANE-30 wants the run's seat id after every compaction, and
  INJ-05 makes no exception for an ambiguous one.
