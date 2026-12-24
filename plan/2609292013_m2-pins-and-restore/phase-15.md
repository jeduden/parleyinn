---
n: 15
title: "A principal creates a room and pins in it"
status: "✅"
result: false
---
# Phase 15: a room to join

Requirements. LANE-35 in part: a principal creates a room through a new
device seat, its create room act the first act of that seat's writer and
its id derived from the seat's first key and 128 random bits; another
create room act naming a room id its seat's first key does not derive is
void and shown; ParleyInn creates no room on its own. `parinn room create`
(§9.5) is a room act that refuses without a terminal (OWN-12).
`parinn pin add --room` takes a room where this node's device key certified
a device seat, and no restore block holds that pin, as no run has a seat
there (PIN-10). ADM-07: a purge of the room keeps none of its title.
Invariants I1, I2, I6 and I10 hold them. M2 now lists LANE-35 in part, as
the own-principal join of LANE-23 needs a room to join.

Design. `parinn room create <title>` mints a seat key, kept in the key
store, derives the room id, and records the create room act in the new
writer and the seat's certificate record in this node's device seat in its
personal room, in one transaction, so a crash leaves at worst a seat key
that no recorded seat has. The title is held in the create room act, takes
PIN-03's bounds, is one non-empty line, and is refused when redaction would
change it. A room or author purge erases it, and the tombstone keeps the
room id and the nonce it derives from. `parinn verify` shows each void
create room act by its address and fails nothing on it; the personal room's
create room act still fails verification. A pin's acts are recorded in this
node's device seat in the pin's room (OWN-02), so an edit or unpin names its
pin by writer and seq, and counts only in that writer. Restore reads the
personal room's acts alone. A listing off a terminal is a recall, which
extends only to rooms the agent has a seat in (RCL-05): the personal room
alone, until joins ship. `--issue` is not taken.

BDD coverage decision: `@LANE-35` and `@PIN-10` stay `@pending`, as their
rows need joins, branch links, rooms an agent creates or other principals.

RED. A store test of one transaction over two writers, `verify` tests of a
void act, and tests of the node, the verbs and the pins.

GREEN. The store, the node, the verbs and `verify`.

Gate. The end-to-end test that a created room's pin reaches no restore
block passes; fmt, clippy and `mdsmith check .` pass.

Still needed for the join, in later phases:

- `parinn run join`;
- the MCP server's run seat in the joined room, and its join request;
- a subagent's join under its parent's;
- restore blocks with the qualifying pins of every room their run has had
  a seat in, with INJ-05's rule for an ambiguous compaction;
- REC-02's last step.
