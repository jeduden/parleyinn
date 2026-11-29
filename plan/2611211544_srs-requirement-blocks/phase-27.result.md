---
n: 27
title: "PRV-08's lines no one typed in a requirement of their own"
status: "✅"
result: true
summary: >-
  PRV-08's five sentences on the lines no one typed at a harness
  session's input are PRV-15, after PRV-14, word for word and in their
  order, with PRV-08's fields. PRV-08 keeps the rest in 47 lines, its
  user class within PRV-15's limits, and ENG-29 names PRV-15 as split
  off from what it guards. The record, the scenario rows, the
  citations, M1's and M7's scopes, Appendix B and C and the parse
  gate's count follow. No scenario comes off @pending.
---
# Phase 27 handoff

## Done

- PRV-15 holds that no line is `user` before its harness session's
  process ancestry is observed, that a transcript line's `harness_meta`
  is untrusted and only the launcher's trusted, that every attachment
  is untrusted, and that a subagent's delegated task and a nested
  harness session's input are untrusted `harness_text`. It keeps
  PRV-08's fields: P0, verified by test, tracing I2.
- PRV-08 keeps the structural fields, the `user` class, the text
  markers, the prompt source, the prompt commitment and its match, the
  open risks, the causal-order condition, the match result and what a
  structural event capture derives is trusted for. Its sentence on the
  `user` class gains "within PRV-15's limits".
- ENG-29 names PRV-15 as split off from the requirements it guards.
  ADR-2611290614 records the move with the author's security analysis,
  for the stakeholder to approve as security reviewer.
- PRV-08's scenario loses the rows of the moved sentences. PRV-15's,
  `@pending`, runs the seven that ran in a block tagged `@runs`, with a
  new row for a transcript line's `harness_meta`. Its subagent row
  stays pending.
- What cites a moved sentence cites PRV-15: the domain model, the data
  model's grid, SEC-13, LMK-01, ASM-11, R8, E1, OQ-51 and the code
  comments. The finding ledger's DM-CC and DM-DN quotes follow them.
  M1's and M7's scopes and M7's plan list PRV-15.
- Appendix B lists PRV-15 under I2 and counts 95 P0 requirements in
  §5–§6; Appendix C gives it PRV-08's personas. The parse gate counts
  243 in §5–§6.
- The srs kind's list in `.mdsmith.yml` keeps PRV-12 alone: PRV-08,
  LANE-01 and LANE-34 leave it.

## Verified

- From a clean build: `mdsmith check .` (639 files), the srs gates,
  the scenario gate, `review-eval check` (242 cases, 75 components),
  the workspace's 4,860 tests, clippy denying warnings and rustfmt
  pass. The cucumber scenarios `@PRV-01` to `@PRV-04`, `@PRV-08`,
  `@PRV-15`, `@REC-26` and `@ENG-29` pass: 31 scenarios, 162 steps.
  Under an agent harness, the rows that observe process ancestry need a
  PID namespace of their own (`unshare -p -f --mount-proc`). The first
  run's ledger test found DM-CC's and DM-DN's quotes citing PRV-08.
- The drift suite catches the 28 cases that inject a file this
  changes.
- `scripts/review-local.sh` against main approves, 31 of 31 agents
  consulted, 1.09 USD, but for the stakeholder's comment on ENG-29 and
  `.mdsmith.yml`. Two reviews of the fixes alone, of 7 and 6 agents at
  0.39 and 0.65 USD, approve on the same terms. Every nit is fixed but
  the first review's on the `harness_meta` row.

## Next

- PRV-12, at 135 lines, is the last requirement past 50. Its split
  lands with its own ADR, the stakeholder's approval, and the consent
  that takes its entry off the srs kind's list.
- #205's nit, U8 for LANE-36 in Appendix C, waits for Appendix C
  written as a list.
- When PRV-15's scenario goes live, its `harness_meta` row also checks
  the sanitized structural fields and the launcher's signed trust: the
  nit the first review left.
