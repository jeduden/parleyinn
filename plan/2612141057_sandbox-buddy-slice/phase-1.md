---
n: 1
title: "A run in a sandbox records and restores"
status: "✅"
result: false
---
# Phase 1: a run in a sandbox records and restores

Requirements. None closes here; the phase proves the slice's test
approach for I1, I3 and I4. No scenario leaves `@pending`, and no `@S<n>`
scenario applies.

RED. In a named sandbox with an owner-only home, `parinn install --yes`
and a recorded run followed by a compaction restore no pin, because
nothing proves it runs there.

GREEN. Run the same steps and fix only what breaks, with the sandbox
named in the phase's result.

Gate. Run the built `parinn` in the sandbox in an isolated home and
confirm the restore block carries the pin.
