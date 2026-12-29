---
n: 19
title: "A subagent joins the rooms of its harness session's main run"
status: "✅"
result: false
---
# Phase 19: one ask seats a run and its subagents

Requirements. LANE-23 in part, as §12.2 scopes M2: a subagent joins under
its harness session's main run's join, as soon as one MCP server holds the
key of that run's seat in the room and the subagent's run-seat key. The
stakeholder ruled that one ask seats an agent and the subagents it started
earlier, which `parinn run join` lists (§9.5). LANE-16 in part: a
subagent's seat has the role of its main run's. PIN-10 and INJ-05 in part:
once every candidate run has a seat in a room, an ambiguous compaction
holds that room's pins. RCL-05: the recall scopes reach the seats a
subagent joined with. Invariants I3, I6, I8 and I10 hold them.

Design. A subagent's join is its seat's first event, like a run's, and
names the room and the subagent's run seat in the personal room. In place
of the ask it names the main run's seat in that room. It adds the seat only
when the join of the seat it names rests on an ask of this node's principal
in the same room. A seat that itself names a main run's seat lets no other
join, so a subagent that a subagent started names the main run's seat too.

The run's MCP server looks at each poll, once it took up the asks, for each
subagent whose run-seat key it holds and that has no seat in a room the main
run joined under that server. One transaction records the join and its seat's
certificate record, and no join request. A join that fails is audited,
counted as `join_refused`, and tried again a second later, as a main run's is.
While capture is off no subagent joins. So a subagent that started before the
ask joins with the run, and a later one at its start.

A subagent whose run-seat key went with an earlier MCP server joins once the
harness continues it, as it then has a new run seat. Until then `parinn run
join` says why it has no seat in the room, and an ambiguous compaction names
that room's pins and holds none of them.

`parinn run join` waits for the run and for each subagent whose run-seat key
its server holds, or may hold when the server's start marker does not read
whole. It lists
every subagent the record holds of that harness session, with its seat, or
that it joins later, or why it has none. `room_join_request` of a subagent
gives its seat, or waits for it when its main run's join was asked for.

BDD coverage decision: `@LANE-16`, `@LANE-23`, `@PIN-10` and `@INJ-05` stay
`@pending`. Each has a row this phase cannot run: other principals, a leave
or a kick, the statement of other pins, signed sandbox states, or the
landmark index.

RED. Tests of a subagent's join and of each one that adds no seat, of the
MCP server's subagents that started before and after the ask, of a join that
fails, of the listing with each reason, of the tool, of the recall scopes,
and of the block once every candidate run joined.

GREEN. `administration::join`, live ingest, the MCP server's poll, the verb
and the tool. The scopes and the restore hook read a run's seats from the
record, so they need no change.

Gate. The end-to-end test passes on the built core: one ask seats a run and
its subagent, the command lists both, a later subagent joins with no further
ask, and a compaction restores the room's pin. fmt, clippy and `mdsmith
check .` pass.
