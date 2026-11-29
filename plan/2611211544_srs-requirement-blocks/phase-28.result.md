---
n: 28
title: "PRV-12's key event logs in four requirements"
status: "✅"
result: true
summary: >-
  PRV-12's sentences are four requirements, word for word and in their
  order, each with PRV-12's fields and its I2 security review sentence:
  PRV-12 keeps the key event logs in 49 lines, PRV-16 holds what
  counts, PRV-17 the lock and the recovery key, and PRV-18 what
  ParleyInn shows, audits and reports. ENG-29 names each part, and the
  srs kind lists no requirement past 50 lines. The record, the
  scenarios, the citations, the scopes and the appendices follow. No
  scenario comes off @pending, and the plan is done.
---
# Phase 28 handoff

## Done

- PRV-12 keeps its first ten sentences and its last: the key event
  logs, the signature kinds, what a key event carries, the inceptions,
  the rotations, the revocations and the void key events.
- PRV-16 holds when an inception, a confirm, a choose or a reject
  counts, the current key event log, a key of this node's own, its
  certificate records and a duplicity. PRV-17 holds the lock, a locked
  key store and the recovery key's custody, a token key's included.
  PRV-18 holds what ParleyInn shows first, audits, counts and reports.
  Each has PRV-12's fields: P0, verified by test and inspection,
  tracing I2, I6 and I10.
- ENG-29 names PRV-16, PRV-17 and PRV-18 by id. ADR-2611290655 records
  the split with the author's security analysis, for the stakeholder
  to approve as security reviewer.
- PRV-12's scenario is four, `@pending`, holding every step it held.
  PRV-12's gains one that copies the rotation's signature.
- What cites a moved sentence cites its part: PRV-01, PRV-13, VIEW-05,
  VIEW-08, PIN-10, REC-24, ADM-06, ADM-07, PEER-06, OQ-53, the
  security section, the reference architecture, the domain model, the
  code comments and the steps. M1's and M7's scopes list the parts.
- Appendix B lists the parts under I2, I6 and I10 and counts 98 P0
  requirements in §5–§6; Appendix C gives them PRV-12's personas. The
  parse gate counts 246 in §5–§6.
- The srs kind's list in `.mdsmith.yml` is gone: every requirement
  holds 50 lines.
- The plan's criteria hold, and it is done. Its second now says what
  the stakeholder ruled on 22 November: a word may run past 80
  columns, as two lines of ENG-42 do. Every rewrite merged through the
  review gate and CI, the checks main's ruleset requires.

## Verified

- From a clean build of the merge with main: `mdsmith check .` (649
  files), the srs gates, the scenario gate, `review-eval check` (244
  cases, 75 components), the workspace's 4,908 tests, clippy denying
  warnings and rustfmt pass, and the cucumber scenario `@ENG-29`, 9
  steps. The scenarios of PRV-11 to PRV-13 and of the parts stay
  `@pending`.
- The drift suite catches the 19 cases that inject a file this
  changes.
- `scripts/review-local.sh` against phase 27's head, 31 of 31 agents
  consulted at 1.22 USD, blocked on one step the split dropped: a
  confirm's signature copied into a reject or a choose. It is back in
  PRV-16's scenario. The nits on two titles, OQ-53 and a comment are
  fixed.
- A review of the fixes alone approves: 14 of 14 agents at 0.92 USD.
  Its nit would move the step to PRV-12's scenario, which records no
  confirm to copy, so it stays.
- The pull request's review blocked on PIN-10's step, which named one
  of the three reason classes PRV-18 fixes; it names all three, each
  with its pin. PRV-18's scenario checks what a reject and a
  `recovered` show first, and the model's void key event cites
  PRV-12; the token key's step cites PRV-17 already.

## Next

- When the parts' scenarios go live, they gain the steps PRV-12's
  never had, the nits the review left: a `recovered` joining an
  inception, a confirm with a presence proof, an enrolled
  authenticator, and what a confirm or a choose shows first.
- OQ-52's closing note keeps PRV-12, as the stakeholder closed it on
  13 October, and §13 is at its token budget.
- #205's nit, U8 for LANE-36 in Appendix C, waits for Appendix C
  written as a list.
