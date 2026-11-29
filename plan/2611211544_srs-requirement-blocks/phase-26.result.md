---
n: 26
title: "LANE-34's forge replies in a requirement of their own"
status: "✅"
result: true
summary: >-
  LANE-34's sentences on a person's reply to a forge issue item are
  LANE-36, after it, word for word but for the last, which each keeps
  for its own failures. LANE-34 keeps the issue link, the forge import
  grant and the imported items in 46 lines, under the srs kind's 50.
  Its scenario, the citations of an issue reply, M9's scope, Appendix B
  and C and the parse gate's count follow. No scenario comes off
  @pending.
---
# Phase 26 handoff

## Done

- LANE-36 holds a person's post responding to a forge issue item and
  the forge reply act that alone sends it, the issue comment when the
  forge has no thread, what the room shows of a send and its echo, no
  silent retry of an ambiguous send, no send from an agent's post or an
  imported item, and that failed sends are counted. It keeps LANE-34's
  fields: P2, verified by test, tracing I2, I4, I6 and I10. LANE-34
  keeps that failed fetches are counted.
- LANE-34's scenario loses its reply steps and checks a failed fetch
  before the revocation. LANE-36's, `@pending`, sets up a forge that
  cannot attach a response to a comment and a refused and an unanswered
  send, and checks what the room shows of each.
- What cites LANE-34 for an issue reply cites LANE-36: the domain
  model's forge reply act and post, the threat model's and the
  register's X6, OQ-21 and `parinn forge-reply send`. The reference
  architecture's bridge component and the register's forge bridge row
  cite both. M9's scope, its plan and UC-008 list LANE-36.
- Appendix B lists LANE-36 under I2, I4, I6 and I10 and counts 39 P2
  requirements in §5–§6; Appendix C gives it LANE-34's personas. The
  parse gate counts 242 in §5–§6.
- The register's wider cell re-pads its rows, so the drift case that
  turns the room-view row on matches it up to its requirements cell.
- #203's nit: `room_create`'s clause cites LANE-01 beside LANE-35.

## Verified

- From a clean build of the change: `mdsmith check .`, the srs gates,
  the scenario gate, `review-eval check` (242 cases, 75 components;
  the evaluation plans no component), the workspace's 4,860 tests,
  clippy denying warnings, rustfmt and the cucumber scenarios `@ENG-21`
  to `@ENG-41` that run pass: 8 scenarios, 81 steps.
- The drift suite catches the 16 cases that inject a file this
  changes. Its first run found the room-view case no longer applying.
- `scripts/review-local.sh` against main approves, 21 of 21 agents
  consulted, 1.03 USD. Its nits are fixed save one: LANE-36 traces I2
  again, the failed fetch comes before the revocation, and LANE-36's
  scenario sets up each send it checks. Appendix C keeps LANE-36 in
  LANE-34's row without U8, as the outbound boundary serves U8 through
  SEC-28, and LANE-08's review replies list no U8 either.

## Next

- PRV-08 and PRV-12 are past 50 lines. Their splits change
  requirements ENG-29 guards, so they land with an ADR the stakeholder
  approves as security reviewer, and with the consent that takes
  LANE-01's and LANE-34's entries off the srs kind's list.
