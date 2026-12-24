---
n: 14
title: "A block over the restore block limit is audited and counted"
status: "✅"
result: false
---
# Phase 14: the restore block limit

Requirements. INJ-07: the restore block limit bounds all but what PIN-08
and PIN-10 make the block carry, and a block those alone keep over it is
audited and counted. I6 and I9 hold it.

Design. `over_limit` costs the whole block by the §8.4 estimate. The
block holds no landmark detail yet, so nothing in it is the limit's to
remove: it is returned as built, with one audit entry under the
`restore_over_limit` counter for each such block. The limit is the
setting in force, which repository configuration may only lower (SEC-11).

BDD coverage decision: `@INJ-07` stays `@pending`, as it needs M3's
landmark index. The count is tested end to end.

RED. A named end-to-end test: a block its pin keeps over the limit is
whole, audited and counted, and one at the limit is not counted.

GREEN. The builder, the hook handler and the audit counter.

Gate. The end-to-end test of the restore block limit passes; fmt, clippy
and `mdsmith check .` pass.
