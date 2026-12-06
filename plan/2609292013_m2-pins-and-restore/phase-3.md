---
n: 3
title: "A pin survives one compaction in the restore block"
status: "🔲"
result: false
---
# Phase 3: a pin survives one compaction in the restore block

Requirements. The thin path of INJ-01: after a pin is added and one
compaction runs, the restore block holds the pin's text word for word.
The full restore builder, budget and naming of omitted pins stay with
later phases. No scenario comes off `@pending` here; the gate is a named
end-to-end test.

RED. An end-to-end test (the `e2e` layer of docs/testing.md) adds a pin
through `parinn pin add --type constraint`, then runs the `SessionStart`
hook with source `compact` in an isolated `PARINN_HOME`. The returned
`additionalContext` holds the pin's text verbatim.

GREEN. Build the restore block from qualifying pins only, as
`TrustedText` (I2, I3).

Gate. The end-to-end test passes; fmt, clippy and `mdsmith check .`
pass.
