---
n: 28
title: "PRV-12's key event logs in four requirements"
status: "✅"
result: false
---
# Phase 28: PRV-12's key event logs in four requirements

Requirements. This is task 6's last pull request. PRV-12 holds 135
lines, the last requirement the srs kind lists past 50. Its sentences
become four requirements, word for word and in their order, each with
PRV-12's fields: P0, verified by test and inspection, tracing I2, I6
and I10.

- PRV-12 keeps the key event logs: which key events count, the
  signature kinds, what a key event carries, the inceptions and the
  genesis log, the rotations, the revocations and the void key events,
  in 49 lines. "These rules", which voids what breaks them, keeps every
  rule it named.
- PRV-16 holds what counts: an inception, a confirm, choose or reject,
  what a reject voids, the current key event log, a key of this node's
  own, its certificate records and a duplicity.
- PRV-17 holds the lock, the key store that is locked or unreachable,
  and the recovery key: where it comes from, how it leaves the node,
  and a token key's.
- PRV-18 holds what ParleyInn shows before a confirm, choose, reject
  or `recovered` takes effect, what it audits and counts, what
  `parinn verify`, `parinn status` and `parinn doctor` report, and the
  Needs you, Catch up and restore-block clauses.

Each part ends with PRV-12's sentence that it passes a recorded I2
security review before it ships, so no moved sentence ships without
one. That sentence is the only one that repeats. No scenario comes off
`@pending`.

ENG-29. PRV-12 and PRV-13 are requirements ENG-29 guards, so the
change lands with an ADR the stakeholder approves as its security
reviewer. ENG-29 names PRV-16, PRV-17 and PRV-18 one by one beside
PRV-15: the review reads the ids it names, so a range would leave the
middle ones unguarded.

The citations. What cites PRV-12 for a moved sentence cites the part
that holds it: PRV-01's and PRV-13's certificate records, VIEW-05's and
VIEW-08's additions, PIN-10's withheld pins, REC-24's and ADM-06's
confirms, the domain model, the CLI's key event log verbs, the security
section's recovery key and listings, the code comments and the
scenario steps. M1's and M7's scopes list the parts. Accepted records,
closed plans and research notes keep PRV-12.

The scenarios. PRV-12's splits into four, `@pending`, each holding the
steps of its part's sentences and the I2 review step.

The appendices. Appendix B lists the parts under I2, I6 and I10 and
counts 98 P0 requirements in §5–§6. Appendix C gives them PRV-12's
personas, in its row. The parse gate counts 246 in §5–§6.

The list. PRV-12's entry leaves the srs kind's list in `.mdsmith.yml`,
which then holds every requirement to 50 lines.

Gate. Each of these is recorded in the handoff:

- `mdsmith check .` passes;
- the srs gates and the scenario gate pass;
- `review-eval check` finds every case applies;
- the drift suite catches every case that injects a file this changes;
- `scripts/review-local.sh` approves but for the stakeholder's comment
  that ENG-29 and the paths CODEOWNERS names wait on.

BDD. No cross-host behaviour: no `@S` scenario.
