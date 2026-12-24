---
n: 16
title: "The owner sets a room's intent, and it restores"
status: "✅"
result: false
---
# Phase 16: the intent pin

Requirements. PIN-06, closed: only `constraint`, `preference` and `intent`
pins restore. LANE-20 in part, as `@PIN-06` needs it: `parinn intent set`
(§9.5) stores a room's intent as its lead pin, of type `intent` at the
highest pin priority and first on the pin list, by the owner's widening
principal act (LANE-26, OWN-12). LANE-35 in part: a room has at most one
intent. PIN-01 names the command beside `parinn pin add`. Invariants I2,
I3, I6 and I10 hold them.

Design. The intent is a pin, so its act is `pin_add`, and
`parinn intent set <room> <text>` takes every check an added pin takes.
`parinn pin add --type intent` is a usage error that names it. A room that
has an intent keeps it until an unpin: another is refused, audited and
counted, whether `parinn intent set` or an accepted configuration brings
it, and the refusal names `parinn pin edit`, which adds a version. Of two
set at the same moment the record keeps the first: the later act is void,
and its command, which reads the pin list again once the act is recorded,
refuses it the same way. So the pin list and the restore block never hold
two.

BDD coverage decision: `@PIN-06` leaves `@pending` and runs whole, and
`@PIN-01` gets a row for `parinn intent set`.
`@LANE-20` stays `@pending`: criteria with stable ids, a check's command,
paths, `parinn intent revise` and `show`, an agent's proposal, and the
version in the restore block's line come in M5.

RED. Unit tests of a room's one intent and its place on the pin list, of
the command, and of a configuration that declares two; and `@PIN-06`.

GREEN. The pin list, the command, and the refusals.

Gate. `@PIN-06` passes under cucumber; fmt, clippy and `mdsmith check .`
pass.

Still open:

- Whether a configuration pin may be an intent, for the stakeholder. It may
  today, and then at any pin priority, where LANE-20 wants the highest.
- `parinn pin list` off a terminal keeps the record's order. The intent
  comes first there with `pin_list` and its `room` (LANE-27).
- `parinn intent set` wants a room id. Only the JSON forms of
  `parinn pin list` and `parinn verify` show the personal room's.
