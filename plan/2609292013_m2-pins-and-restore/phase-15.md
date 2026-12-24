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
create room act naming a room its seat does not derive is void and shown;
ParleyInn creates no room on its own. `parinn room create` (§9.5) is a
room act that refuses without a terminal (OWN-12). `parinn pin add --room`
takes a room where this node's device key certified a device seat, and no
restore block holds that pin, as no run has a seat there (PIN-10).
Invariants I1, I2, I6 and I10 hold them. No milestone lists LANE-35: the
own-principal join of LANE-23 needs a room to join.

Design. `parinn room create <title>` mints a seat key, kept in the key
store, derives the room id, and records the create room act in the new
writer and the seat's certificate record in the node's device seat in one
transaction, so a stopped run leaves at worst a key that names no seat.
The title is held in the create room act, takes PIN-03's bounds, is one
non-empty line, and is refused when redaction would change it.
`parinn verify` shows each void create room act by its address and fails
nothing on it; the personal room's genesis act still fails verification.
A pin's acts are recorded in the device seat of its room (OWN-02), so an
edit or unpin names its pin by writer and seq. Restore reads the personal
room's acts alone. A listing off a terminal is a recall, so it holds the
personal room's pins alone (RCL-05). `--issue` is not taken.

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
- restore blocks that seat each run in its rooms, with INJ-05's rule for
  an ambiguous compaction;
- REC-02's last step.
