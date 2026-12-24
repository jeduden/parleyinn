---
n: 17
title: "A run joins a room its principal asks for, and restores its pins"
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
  it covers the branches the room names later. It refuses a subagent's run and
  a run no MCP server serves, each audited and counted.
- The run's MCP server records the join request, the join and the seat's
  certificate record together (LANE-23). A run's seats derive from the record,
  and a join no ask covers adds no room.
- `room_join_request` gives the seat id, or is refused, audited and counted as
  `join_refused`. Recall reaches the rooms a run joined (RCL-05).
- A restore block names the run's rooms and holds their pins (PIN-10), or names
  and counts the ones only some candidate run qualifies for, as
  `restore_run_ambiguous` (INJ-05).
- `e2e_room` proves the join, the restore and the ambiguous compaction on the
  built core.

### Next

- A subagent's join under its parent's. Until it ships, a harness session that
  ran a subagent has a joined room's pins named, never restored, after a
  compaction. Whether a principal may ask for a subagent's run too is the
  stakeholder's to rule.
- REC-02's last step fills `RunRooms::earlier`, the rooms of an agent's
  earlier runs; `PIN-08` waits for it.
- `parinn purge --run` and `parinn quarantine add --run` reach the writers a
  run has in the personal room, not those of the seats it joined with.
- `parinn verify` shows no join that names no ask of this node's principal.
- Room acts are not signed with the seat key yet, as no event is signed before
  seals.
- LANE-30 wants the run's seat id after every compaction and INJ-05 makes no
  exception for an ambiguous one, so M7 needs a ruling.
