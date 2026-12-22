---
n: 8
title: "Doctor shows each change before it makes a home owner-only"
status: "✅"
result: false
---
# Phase 8: `parinn doctor --fix` shows each change before applying it

Requirements. ADM-10. `parinn doctor` changes no mode. `parinn doctor
--fix` shows each change before it applies it. Invariant I7 holds it.

Design. The one thing `--fix` mends is a home other OS users can reach
(SEC-02). It walks the home as the check every command makes does, and
lists each `chmod` before it makes any. A symbolic link inside the home,
another OS user's path or another home id refuses the whole run. A home
that holds no `store.db` is left as it is, so a `PARINN_HOME` naming an
unrelated directory gets no recursive `chmod`. Each line is written and
flushed before its change. A directory's change comes before those of
what it holds. Plain `doctor` names the same changes and exits 1. With
`--json` the changes `--fix` makes go to stderr.

Not here. ADM-17's `doctor` half, reporting the executable each installed
command resolves to, is a later phase, now that the plugin bundle (phase 7) has landed.

BDD coverage decision: `@ADM-10` drops `@pending`. It shows the change
line and both modes; the core's unit tests prove the line comes first.

RED. Unit tests fail: `--fix` is an unknown flag, and a loose home is
only refused.

GREEN. The mode changes of a loose home, `--fix`, and the scenario's
steps.

Gate. `@ADM-10` passes under cucumber; fmt, clippy and `mdsmith check .`
pass.
