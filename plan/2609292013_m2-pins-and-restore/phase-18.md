---
n: 18
title: "A run joins a room at its principal's ask, and the room's pins restore to it"
status: "✅"
result: false
---
# Phase 18: a run with a seat in more than one room

Requirements. LANE-23 in part, as §12.2 scopes M2: `parinn run join <run>
<room>` (§9.5) is the principal's ask, a widening act that says it covers
the branches the room names later. The MCP server that holds the run's
run-seat key then records its join request and its join. A join request
made without that ask is refused, audited and counted. LANE-16 in part:
the ask gives the seat the contributor role. PIN-10 in part: a restore
block holds the pins of every room the run has had a seat in, and names
those rooms by id. INJ-05's rule for an ambiguous compaction lands with
it, as two runs of a harness session can now differ in their rooms.
RCL-05: each recall scope reaches the seats a run joined with. Invariants
I2, I3, I6, I8 and I10 hold them.

Design. The ask is a `join_ask` act in this node's device seat in the
room (OWN-02). It names the room, the run seat its MCP server holds in
the personal room, and the role, and covers that run seat alone. A server's
start marker names the run seats whose keys it holds, and a run with none
there takes no ask. The MCP server looks for new asks beside its live
ingest. For one naming such a run seat, it mints a seat key it keeps in
memory. One transaction records the join request, the join as the new
writer's first event, and the certificate record. The join names the ask
and the run's personal-room seat. So a run's seats derive from the record,
no table keeps them, and a join no ask covers adds no seat.
`room_join_request` returns the seat id once the join takes effect.

A start or a prompt restores for the main run. A compaction may be of any
run of its harness session in the record, or of a subagent whose transcript
ingest has not recorded, as no run carries a sandbox state yet (PRV-08,
OQ-40). It restores the pins of the rooms all of them have had a seat in,
and names each other pin by id and room id, with their count, counted as
`restore_run_ambiguous`. A pin stands under its room's id, in PIN-08's
order. A quarantine's selector reaches each such room's pins (I5).

`parinn run join` refuses a subagent's run, as a subagent joins under its
parent's join alone. The stakeholder ruled that a run's join also joins
the subagents it already started. That lands with the subagent's join, not
here: LANE-23 changes with it, and so does INJ-05's scenario, which seats a
subagent in a room its parent has no seat in. LANE-30 waits for
M7 (OQ-62).

BDD coverage decision: `@LANE-23`, `@PIN-03`, `@PIN-08`, `@PIN-10` and
`@INJ-05` stay `@pending`. Each has a row this phase cannot run: other
principals, OQ-56, an earlier run's rooms, the statement of other pins,
signed sandbox states, a room act's signature (LANE-24), or that subagent's
seat.

RED. Tests of the ask, of each join on no ask for its run and room, of the
MCP server's join, of the verb and the tool with each refusal, of the
recall scopes, and of the block for one run or several.

GREEN. The record, the store, `administration::join`, live ingest, the
verb, the tool, the scopes, the restore builder and the hook.

Gate. The end-to-end tests pass on the built core: a compaction restores
the pin of a room its run joined, and after a subagent started names it
instead. fmt, clippy and `mdsmith check .` pass.
