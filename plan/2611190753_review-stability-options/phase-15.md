---
n: 15
title: "A shared section's change is evaluated on each model"
status: "✅"
result: false
---
# Phase 15: a shared section's change on each model

Requirements. ENG-32 changes: a pull request that changes only a
shared section has the cases of one component per distinct set of such
sections and model run, where it ran one per set. Its scenario's step
says so, and no scenario comes off `@pending`. The change is to the
gate's rules, so it lands only once the stakeholder chooses it.

What happened. Plan 2611211544's phase 17 changed the shared sections
of 59 agent files. The evaluation planned 41 components, one for each
set of shared sections, and let persona-agent, a consultant on the
consultants' model, stand for persona-security-officer, which the
review runs as a specialist on haiku. The reviewer-engineer agent read
it as a gap, and the security persona's cases were run by hand.

Why it happens. The plan groups the components by the sections they
include, as ENG-32 asks, since they hold the same text. A model reads
the same text its own way, so a component that passed on one model
does not cover one that runs on another.

The rule. The plan groups by the sections a component includes and the
model it runs on, a consultant that names none on the consultants'
model. On phase 17's change it plans one component more,
persona-security-officer.

RED. The plan's unit test of two components with the same sections on
two models, the engineering check's test, ENG-32's step run against the
personas' shared section, and a drift case that groups by the sections
alone fail.

GREEN. The plan keys a set by its sections and its model; ENG-32, its
step, the engineering check, docs/review-evaluation.md and the
evaluation's decision record, ADR-2610311947, say so.

Gate. `review-eval plan` on phase 17's change plans
persona-security-officer. The workspace's tests, the srs gates, the
scenario gate, the cucumber scenarios `@ENG-27` and `@ENG-32`, the
drift cases that inject the plan, `review-eval check` and `mdsmith
check .` pass, and `scripts/review-local.sh` approves.

BDD. No cross-host behaviour: no `@S` scenario.
