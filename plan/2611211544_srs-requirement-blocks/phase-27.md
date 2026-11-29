---
n: 27
title: "PRV-08's lines no one typed in a requirement of their own"
status: "🔳"
result: false
---
# Phase 27: PRV-08's lines no one typed in a requirement of their own

Requirements. This is task 6's next pull request. PRV-08 holds 63
lines, thirteen past the 50 the srs kind allows. Five of its sentences
become PRV-15, after PRV-14 at the end of §5.2, word for word and in
their order: no line is `user` before its harness session's process
ancestry is observed, a transcript line's `harness_meta` is untrusted,
every attachment is untrusted, and a subagent's delegated task and a
nested harness session's input are `harness_text`. PRV-08 keeps the
structural fields, the `user` class and the text markers, the prompt
commitment and its match, the open risks and what a structural event
capture derives is trusted for, in 47 lines. That is all I2 cites it
for: its hook observations and its matched `user` events. PRV-15
keeps PRV-08's fields: P0, T, I2. No scenario comes off `@pending`.

ENG-29. PRV-08 is a requirement ENG-29 guards, so the change lands
with an ADR the stakeholder approves as its security reviewer. ENG-29
names PRV-15 beside PRV-08, so no sentence leaves the guard by moving.

The citations. What cites PRV-08 for a sentence PRV-15 now holds cites
PRV-15: the domain model's subagent, `harness_meta`, nested harness
session and attachments, the data model's subagent start and harness
session a tool call starts, the security section's and the restore
section's nested sessions, and the code comments on process ancestry,
a nested session or a transcript line's `harness_meta`. M1's and M7's
scopes and M7's plan list PRV-15 beside PRV-08. Research notes, closed
plans and accepted ADRs keep what PRV-08 held when they were written.

The scenarios. PRV-08's loses the rows of the moved sentences.
PRV-15's, `@pending`, takes them, those that run in a block tagged
`@runs`, and gains a row for a transcript line's `harness_meta`.

The appendices. Appendix B lists PRV-15 under I2 and counts 95 P0
requirements in §5–§6. Appendix C gives it PRV-08's personas, in
PRV-08's row. The parse gate counts 243 in §5–§6.

The list. PRV-08's entry leaves the srs kind's list in `.mdsmith.yml`,
and so do LANE-01's and LANE-34's, which phases 25 and 26 left for the
next change to that file. PRV-12 stays listed until it is split.

The nit #205's review left. It is right that LANE-36, which sends only
on a person's forge reply act, serves the security officer, as LANE-34,
which keeps imported items untrusted, does. U8 in their row widens
Appendix C's persona column and pads all 110 lines of its table again,
about 90 KB of diff for its specialist in a change ENG-29 guards. It
waits for Appendix C written as a list, where it changes one line.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass;
- `review-eval check` finds every case applies;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves but for the stakeholder's comment
  that ENG-29 and the paths CODEOWNERS names wait on.

BDD. No cross-host behaviour: no `@S` scenario.
