---
n: 18
title: "A run joins a room at its principal's ask, and the room's pins restore to it"
status: "✅"
result: true
summary: >-
  `parinn run join` records the ask and the run's MCP server its join; a
  restore block holds a joined room's pins, or names them after an
  ambiguous compaction; five scenarios stay `@pending`.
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
- A quarantine excludes pin versions of each room this node has a device seat
  in, not of the personal one alone, and `parinn pin list` and `parinn
  quarantine` say so (PIN-10, SEC-12).
  A cut one names the newest version it had seen of the pins it matches in each
  other room, as no event cites the chain head of a writer in another room.
- `parinn purge --run`, `parinn quarantine add --run` and a backup restore's
  check of quarantined runs reach the seats a run joined with (I5).
- A join that cannot be read or is on no ask adds no room, and a pin that names
  no room id does not restore; each is counted (I6). No join that names no run
  held here closes a residual risk (OWN-22). A purged act without its tombstone
  fails what derives from it (I5).
- A cut quarantine whose named versions do not read counts as having seen every
  version. One whose selector does not read excludes nothing. Both are counted.
- `e2e_room` proves the join, the restore and the ambiguous compaction on the
  built core.

### Next

- A subagent's join under its parent's. The stakeholder ruled that a run's join
  also joins the subagents it already started, which the command lists. LANE-23
  changes with it, and INJ-05's scenario, which seats a subagent in a room its
  parent has no seat in. Until it ships, once the harness has started a subagent
  in a harness session, the restore block after a compaction names a joined
  room's pins and holds none of them.
- Blocker: `@PIN-03` and `@PIN-08` cannot leave `@pending` before REC-02's last
  step, which fills `RunRooms::earlier`, the rooms of an agent's earlier runs.
- `parinn verify` shows no join that names no ask of this node's principal.
- Room acts are not signed with the seat key yet, as no event is signed before
  seals.
- OQ-61, before M7: LANE-30 wants the run's seat id after every compaction, and
  INJ-05 makes no exception for an ambiguous one.
