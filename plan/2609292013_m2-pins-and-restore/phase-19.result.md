---
n: 19
title: "A subagent joins the rooms of its harness session's main run"
status: "✅"
result: true
summary: >-
  One ask seats a run and the subagents its MCP server holds run-seat keys
  of, later ones at their start; `parinn run join` lists each; a compaction
  then holds the room's pins; the scenarios stay `@pending`.
---
## Handoff

### Done

- A subagent's join names its main run's seat in the room in place of an ask,
  and adds its seat only when that seat joined on an ask of this node's
  principal (LANE-23, I8). Both have the contributor role, the subagent's
  with no assignment of its own (LANE-16). A subagent that a subagent started
  joins under the main run too. A run's seats still derive from the record
  alone (I10).
- The MCP server joins each subagent whose run-seat key it holds, at the poll
  that takes up the ask or at the subagent's start. Each try that
  fails is audited and counted as `join_refused`, and the next is a second
  later (I6). While capture is off no subagent joins (ADM-02).
- `parinn run join` says that the ask covers the subagents, and lists each with
  its seat or why it has none (§9.5), its name safe for a terminal (SEC-06).
  `room_join_request` gives a subagent its seat, or waits for it.
- Once every candidate run has a seat in a room, an ambiguous compaction holds
  its pins (INJ-05, PIN-10). The recall scopes reach a subagent's seats
  (RCL-05).
- `e2e_room` proves on the built core that one ask seats a run and its
  subagents, and that one from before an MCP server's restart leaves the pin
  only named until the harness continues it.

### Next

- No join says which harness session its run is of, so the record cannot check
  that a subagent's join names its own main run's seat (LANE-23). The MCP
  server that records the join picks it. Both seats are this node's own (I8).
- No role assignment changes a run seat's role before M7, so each has the
  contributor role from its certificate. From then on a subagent's role must
  derive from its main run's seat (LANE-16).
- A restore reads every join on the node. In a release build that took 9 ms for
  1,000 joins and 20 ms for 2,000, and 40 ms at 2,000 when 100 subagents'
  certificates are checked. It grows in step, so near 10,000 joins it nears
  NFR-01's budgets. M5's benchmarks need such a store, and an index on the run
  seat a join names.
- LANE-35's `room_create` gives a run a room with no ask. A subagent's join
  there needs a rule before that tool ships.
- Live ingest reads every `.jsonl` file among a harness session's subagents.
  One not named `agent-*` counts as another main run's transcript.
- M7 rules what a subagent's seat becomes when its main run's seat leaves or is
  kicked.
