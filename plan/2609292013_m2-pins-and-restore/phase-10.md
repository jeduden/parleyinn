---
n: 10
title: "An edit adds a pin version and keeps every earlier one"
status: "✅"
result: false
---
# Phase 10: pin versions and the unpin

Requirements. PIN-04: a pin version is immutable, an edit adds one and
keeps every earlier one and the pin's type and priority, and changing
its type, priority or room is an unpin then a new pin.

BDD coverage decision: `@PIN-04` drops `@pending`, its steps bound in
`tooling/scenario/tests/bdd/pins.rs`. No `@S<n>` scenario applies.

Design. `parinn pin edit PIN TEXT` and `parinn pin unpin PIN` name a
pin by the address of its creating event and record the widening acts
`pin_edit` and `pin_unpin` in the device seat's writer, or the neutral
`verdict_unpin` for a verdict pin (OWN-11). The new text
passes every check an added pin's text passes. Pins are folded from the
three pin acts (I10), so the restore block holds the current version of
each pin not unpinned.

Not in this phase. A configuration pin edited or removed in the
configuration still adds no version and unpins nothing: its slot is not
yet recorded on its pin act. The room acts PIN-01 names for a pin of a
type that does not restore wait for room acts, as `parinn pin add`
does.

RED. `@PIN-04` fails: there is no `pin edit`.

GREEN. The two acts, the fold and the two CLI words.

Gate. `@PIN-04` passes under cucumber; fmt, clippy and
`mdsmith check .` pass.
