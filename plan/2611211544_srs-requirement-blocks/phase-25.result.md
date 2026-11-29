---
n: 25
title: "LANE-01's rooms and branches in a requirement of their own"
status: "✅"
result: true
summary: >-
  LANE-01's sentences on rooms and branches are LANE-35, word for word,
  after LANE-15, so LANE-01 keeps the personal room and where each
  event is written in 33 lines, under the srs kind's 50. Its scenario,
  the citations of a room's creation, its id and its branches, Appendix
  B and C and the parse gate's count follow. No scenario comes off
  @pending.
---
# Phase 25 handoff

## Done

- LANE-35 holds what a room holds, a branch's identity, who creates a
  room and how, a room's id, which room a branch belongs to, how its
  branch links resolve and a branch name's sanitizing, word for word:
  P0, verified by test, tracing I1 and I10. LANE-01 keeps the personal
  room and where each event is written, in 33 lines.
- LANE-01's scenario loses its steps on rooms and branches. LANE-35's,
  `@pending`, holds them, and steps for a branch's identity, the
  agent's room owned by its principal, a branch moving only as LANE-35
  allows, a foreign room's branch link voiding none, and a branch name
  sanitized per LMK-03.
- What cites a room's creation, its id, a branch's identity, its room
  or its branch links cites LANE-35: the command-line interface, the
  MCP tools, the commit hook, LANE-28, the Catch up list, the lifecycle
  grid, OQ-36, OQ-42, OQ-46, OQ-50, the domain model, two ADRs, and the
  record and room crates. What also says where an event or a room act
  is written keeps LANE-01. The finding ledger's quotes follow; the
  change log's dated entries cite what LANE-01 held then.
- Appendix B lists LANE-35 under I1 and I10 and counts 94 P0
  requirements in §5–§6; Appendix C gives it LANE-01's personas. The
  parse gate counts 241 requirements in §5–§6.
- #200's nit: the check that a review stores no partial weighing names
  each entry of the answer store that does not read.

## Verified

- From a clean build of the merge with main, which holds #199:
  `mdsmith check .`, the srs gates, the scenario gate, `review-eval
  check` (242 cases, 75 components; the evaluation plans no
  component), the workspace's 4,788 tests, clippy denying warnings,
  rustfmt and the cucumber scenarios `@ENG-21` to `@ENG-41` that run
  pass: 8 scenarios, 81 steps.
- The drift suite catches the 7 cases that inject a file this changes.
- `scripts/review-local.sh` against main, 25 of 25 agents each run.
  The second and third approve, 0.76 and 0.95 USD. The first and
  fourth block only on a reviewer's line on a place it found sound: a
  generalist's of severity `none`, then three of
  domain-model-git-and-forge's that cite no id. Their nits are fixed
  save four, declined: the change log's; the model's Branch entry's,
  which names no provisional identity, as on main; VIEW-08's, whose
  citation names where a voided branch link is defined; and the
  delivery plan's, as the spec says.

## Next

- LANE-34, PRV-08 and PRV-12 are past 50 lines. PRV-08's and PRV-12's
  splits change requirements ENG-29 guards, so they land with its ADR
  and the stakeholder's consent, which takes LANE-01's and SEC-31's
  entries off the srs kind's list too.
- A reviewer writes a line on a place it found sound, which the
  review reads as blocking: a generalist's of severity `none` or
  `note`, a domain-model specialist's citing no id. The generalists'
  and model specialists' report sections lack the other specialists'
  rule that what is fine gets no line; the options go to the
  stakeholder.
- The workflow's comment on a review that left an agent out still
  cites ENG-28.
