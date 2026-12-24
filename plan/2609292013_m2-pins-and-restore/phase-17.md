---
n: 17
title: "A quarantined pin version leaves the restore block"
status: "🔳"
result: false
---
# Phase 17: quarantine reaches the restore block

Requirements. PIN-10 in part: a pin version counts as absent while it is
quarantined, the intent's included, so the pin restores by its newest
version left, or by none. SEC-12 in part: a quarantine that removes a pin
or a pin version from a restore block is a widening principal act, one that
removes nothing from it a cut act, and a version recorded after a cut
quarantine restores until a widening one. OWN-11 and OWN-12 gate it as any
widening act: a terminal, and the risk acceptance while a run leaves
residual risks open. Invariants I2, I3, I5 and I10 hold them.

What it mends. `parinn quarantine add --range <pin>` said the pin was
quarantined and exited 0, and the next restore block still held its text:
restore read the pin list, never the quarantines, and the act was a cut act
whatever it removed. This plan's row for `PIN-10` did not say so.

Design. The qualifying pins are derived from the principal's acts, in the
order they were recorded, and the restore builder gets those alone. The pin
list is room state and stays as it was. The act states its class, which the
command takes from what restores as it records it. The derivation holds each
class to what it may do, whatever was recorded in the same moment: a widening
quarantine excludes each version its selector matches, recorded before or
after it, and a cut one never a version that restored. `parinn quarantine
add` and `release` say what each pin they match restores by, with the address
of that version, as `parinn pin list` shows only the pin's own. That list
names the version a pin qualifies by, and shows no quarantined text: that is
for the forensic view (VIEW-11), and a listing off a terminal returned a
quarantine marker already.

BDD coverage decision: `@SEC-12` and `@PIN-10` stay `@pending`, the first for
its `--flag` row (PRV-07) alone. The step of `@SEC-12` on what a quarantine
removes from a restore block showed only that no pin was there to remove; it
now quarantines one.

RED. Unit tests of the qualifying pins, of the act's class and of the three
verbs; and the end-to-end test.

GREEN. The derivation, the restore builder's input, the class and the verbs.

Gate. A named end-to-end test: a quarantined pin leaves the restore block
until its release; fmt, clippy and `mdsmith check .` pass.
