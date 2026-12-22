---
n: 7
title: "The builder takes trusted text, and the block ends with the recall hint"
status: "✅"
result: false
---
# Phase 7: the builder takes trusted text, with the recall hint

Requirements. INJ-03: the restore builder accepts only `TrustedText`,
which only the `restore_block` crate builds. INJ-06: an identical record
yields a byte-identical restore block. INJ-09: content with provenance
`harness_text`, a compaction summary included, never appears in a restore
block. Of INJ-01, the recall hint alone. Invariants I2, I3 and I10 hold
them.

Design. `pin_lines` makes the qualifying pins' lines and counts those it
refuses. `block` takes `TrustedText` alone and ends with the recall hint,
one fixed line naming the `event_search` tool. The pins heading stands
only above pin lines, so a compaction restart with no restoring pin still
returns a block. Other `SessionStart` sources stay as they were.

BDD coverage decision: `@INJ-03`, `@INJ-06` and `@INJ-09` drop `@pending`
and bind in `tooling/scenario/tests/bdd/restore.rs`. `@INJ-01` stays
`@pending`: PIN-10's statement and the landmark index are not built.
`@INJ-08` stays `@pending`: it needs a structural field in the block.

RED. The unit tests of `restore_block` name `pin_lines`; each bound
scenario fails as unbound, and `@INJ-03` finds no `compile_fail` doctest.

GREEN. The builder, the doctests and the steps.

Gate. `@INJ-03`, `@INJ-06` and `@INJ-09` pass under cucumber; fmt, clippy
and `mdsmith check .` pass.
