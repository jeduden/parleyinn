---
n: 17
title: "A quarantined pin version leaves the restore block"
status: "✅"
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
whatever it removed.

Design. The qualifying pins are derived from the principal's acts, in the
order they were recorded, and the pin lines of a restore block are built from
those alone. The pin list is room state and stays as it was. The act states
its class, which the command takes from what restores as it records it. The
derivation holds each class to what it may do, whatever was recorded in the
same moment: a widening quarantine excludes each version its selector matches,
recorded before or after it, and a cut one never a version that restored.
After several node identity changes, the replaced device seats' acts are now
read in the order the seats replaced each other.

`parinn quarantine add` and `release` say by which version each pin they cover
restores, with the address of that version, as `parinn pin list` shows only the
pin's own. The verbs that record a pin version say when a quarantine in force
excludes it. At a terminal, `parinn pin list` names the version a pin restores
by, and shows no quarantined text: that is for the forensic view (VIEW-11).

BDD coverage decision: `@SEC-12` and `@PIN-10` stay `@pending`, the first for
its `--flag` row (PRV-07) alone. The step of `@SEC-12` on what a quarantine
removes from a restore block ran where no pin was. In each row that runs it
now quarantines the newest version of a pin that restores: refused while
residual risks are open, then taken as a widening act, and the pin restores by
its earlier version.

RED. Unit tests of the qualifying pins, the act's class and the verbs, and the
end-to-end test.

GREEN. The derivation, the restore builder's input, the class and the verbs.

Gate. A named end-to-end test: a quarantined pin leaves the restore block
until its release; fmt, clippy and `mdsmith check .` pass.

Closed since: a type keeps a quarantined pin version out of the restore block.
The restore builder takes `QualifyingPins`, which only the derivation makes, and
two drift cases prove the check that holds it (INJ-03, ENG-27).

Still open:

- A pin whose versions are all quarantined is not stated in the restore
  block. That is PIN-10's statement of other pins, in the plan's table.
- Off a terminal, `parinn pin list` does not say by which version a pin
  restores.
- The rest of SEC-12 waits for what it covers: landmarks in a restore block
  (M3), a pin candidate's confirmation, endorsements, trust grants and
  delegated tasks.
- A quarantine act whose selector does not read, and a node identity change
  event that names no replaced seat, are passed over uncounted (I6).
- No benchmark times the build of a restore block (ENG-15):
  `hook_session_start` runs in a home with no device key.
