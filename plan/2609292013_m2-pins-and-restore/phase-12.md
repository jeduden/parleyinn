---
n: 12
title: "Pins over the pin budget are omitted whole and named"
status: "✅"
result: false
---
# Phase 12: pins over the pin budget

Requirements. PIN-08: the pins that fit the pin budget are injected in
order, those of rooms the run has a seat in first, then intents, pin
priority and creating address. A pin that does not fit is omitted whole,
later ones that fit are still taken (OQ-50 gap (k)), and the restore
block names each omitted pin by id with their count, audited.
It also names each one's room id, which PIN-10 asks for. Invariants
I2, I3 and I6 hold them.

Design. `pin_lines` takes the pin budget and costs each pin by the
estimate of its text (§8.4). The omission lines are `TrustedText` of fixed
text, a count, addresses and room ids. A room that is no room id is not
repeated. The audit log states the count once for each block, under the
`restore_pin_omitted` counter. The pin budget is the setting in force, so
a lower one applies only once accepted (ADM-04).

BDD coverage decision: `@PIN-08` stays `@pending`, as it needs a room an
earlier run had a seat in. The personal room's part is tested end to end.

RED. The unit tests of `restore_block` name the pin budget.

GREEN. The builder, the hook handler and the audit entry.

Gate. The end-to-end test of pins over the budget passes; fmt, clippy and
`mdsmith check .` pass.
