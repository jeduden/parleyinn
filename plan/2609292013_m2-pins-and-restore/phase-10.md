---
n: 10
title: "A restore block on a fresh start and on a prompt"
status: "✅"
result: false
---
# Phase 10: a restore block on a fresh start and on a prompt

Requirements. INJ-02: a `SessionStart` with source `startup`, `resume`,
`clear` or `fork` returns the qualifying pins and, once a room of the run
has history, the recall hint. INJ-04: a prompt returns what INJ-02 returns,
only while `restore_block.on_prompt` is on, built from `TrustedText` and
audited. Invariants I2 and I3 hold them.

Design. `pins_block` is the block without the recall hint. A room has
history once a run seat holds an event in it. Only the personal room is
checked. A run has no other seat until room joins ship, and that plan
widens the check. With neither pin nor history there is no block. A home
with no node is quiet. A prompt's block is audited before it is written.
If the audit log cannot take the entry, the block is kept back.

BDD coverage decision: `@INJ-04` drops `@pending`. `@INJ-02` stays
`@pending`, as the landmark index is not built. Its default is tested end
to end.

RED. The end-to-end tests of a fresh start and of a prompt get no answer.

GREEN. The builder, the hook handler, the audit entry and the steps.

Gate. `@INJ-04` passes under cucumber; fmt, clippy and `mdsmith check .`
pass.
