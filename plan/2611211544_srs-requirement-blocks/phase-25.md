---
n: 25
title: "LANE-01's rooms and branches in a requirement of their own"
status: "✅"
result: false
---
# Phase 25: LANE-01's rooms and branches in a requirement of their own

Requirements. This is task 6's next pull request. LANE-01 holds 51
lines, one past the 50 the srs kind allows. Its sentences on rooms and
branches become LANE-35 at the end of §5.11's first file, word for
word: what a room holds, a branch's identity, who creates a room and
how, a room's id, which room a branch belongs to, how its branch links
resolve, and a branch name's sanitizing. LANE-01 keeps the personal
room and the routing of each event to one seat's writer, in 33 lines.
LANE-35 keeps LANE-01's fields: P0, T, I1 and I10. No scenario comes
off `@pending`.

Why routing stays. Most citations of LANE-01 are for routing: the
lifecycle grid's room membership column, the MCP tools, the room
requirements and open questions on where an act goes, the room
crate's routing and its manifest, which the stakeholder owns. They
stay true. The personal room stays, since routing falls back to its
seat.

The citations. Each that cites LANE-01 for a room's creation, its id,
a branch's identity, its room or its branch links cites LANE-35: the
CLI, the MCP tools, the commit hook, LANE-28, the Catch up list, the
lifecycle grid, OQ-36, OQ-42, OQ-46 and OQ-50, the domain model, two
ADRs, and the record and room crates. The change log keeps its dated
entries.

The scenarios. LANE-01's loses its steps on rooms and branches.
LANE-35's, `@pending`, has a principal and an agent each create a
room, one name three branches, one with no remote, and the other a
branch the first holds. It holds those steps, the agent's room owned
by its principal, and a branch name sanitized per LMK-03.

The appendices. Appendix B lists LANE-35 under I1 and I10 and counts
94 P0 requirements in §5–§6. Appendix C gives it LANE-01's personas,
U2, U3 and U4, in LANE-01's row. The parse gate counts 241 in §5–§6.

What waits. The srs kind still lists LANE-01 at 51 lines. Its entry
leaves with the next change to `.mdsmith.yml`, which asks the
stakeholder's consent; this change leaves that file as it is. The
delivery plan names LANE-01's routing in M1, still true. It named no
milestone for the sentences LANE-35 takes, and still names none.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass;
- `review-eval check` finds every case applies, and the evaluation
  plans no component;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
