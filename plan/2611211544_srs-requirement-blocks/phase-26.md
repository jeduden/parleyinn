---
n: 26
title: "LANE-34's forge replies in a requirement of their own"
status: "🔳"
result: false
---
# Phase 26: LANE-34's forge replies in a requirement of their own

Requirements. This is task 6's next pull request. LANE-34 holds 60
lines, ten past the 50 the srs kind allows. Its sentences on a
person's reply to a forge issue item become LANE-36, after it at the
end of §5.11's second file, word for word but for its last sentence:
LANE-34 keeps that failed fetches are counted, and LANE-36 says so of
failed sends. LANE-34 keeps the issue link, the forge import grant and
the imported items, in 46 lines. LANE-36 keeps LANE-34's P2 and T and
traces I4, I6 and I10, the invariants its sentences serve; I2 stays
with LANE-34's untrusted events. No scenario comes off `@pending`.

The citations. What cites LANE-34 for a reply to an issue cites
LANE-36: the domain model's forge reply act and post, the threat
model's and the boundary register's rejected write-back, OQ-21 and
`parinn forge-reply send`. The reference architecture's bridge
component and the register's forge bridge row, which name its reads
and its sends, cite both. M9's scope, its plan and UC-008 list LANE-36
beside LANE-34. Research notes and closed plans keep what LANE-34 held
when they were written.

The scenarios. LANE-34's loses its reply steps and checks a failed
fetch. LANE-36's, `@pending`, has a person with post capability reply
to an imported issue comment through their own forge reply act. It
checks that an agent's post or an imported comment alone sends
nothing, and that a failed and an ambiguous send are shown, the
ambiguous one not retried.

The appendices. Appendix B lists LANE-36 under I4, I6 and I10 and
counts 39 P2 requirements in §5–§6. Appendix C gives it LANE-34's
personas, in LANE-34's row. The parse gate counts 242 in §5–§6.

The nit #203's review left. `room_create`'s clause in §9 cites LANE-01
beside LANE-35, as it says which seat the act is written from.

What waits. The srs kind still lists LANE-34 at 60 lines. Its entry
leaves with the next change to `.mdsmith.yml`, which asks the
stakeholder's consent; this change leaves that file as it is.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass;
- `review-eval check` finds every case applies, and the evaluation
  plans no component;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
