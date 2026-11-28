---
n: 15
title: "A shared section's change is evaluated on each model"
status: "✅"
result: true
summary: >-
  A pull request that changes only a shared section has the cases of
  one component per distinct set of such sections and model run, where
  it ran one per set. On plan 2611211544's phase 17 the plan now holds
  persona-security-officer, on haiku, beside persona-agent. ENG-32 and
  its scenario's step change; no scenario comes off @pending.
---
# Phase 15 handoff

## Done

- The evaluation plan keys each set of components a shared section's
  change reaches by the sections they include and the model each runs
  on, a consultant that names none on the consultants' model.
- ENG-32 asks for one component per distinct set of such sections and
  model. Its scenario's step reads the personas' shared section, which
  persona-security-officer reads on haiku and the other seven on the
  consultants' model. The engineering check, review-evaluation.md and
  ADR-2610311947 say the same.
- A drift case groups the plan by the sections alone. The case of a
  plan listing every component follows plan.rs's new lines.

## Verified

- RED: the plan's unit test with a haiku component, `@ENG-32`'s step
  and the engineering check's test over the checkout's persona-review.md
  and review-security.md failed on the plan as it was. The last reaches
  review-security on sonnet and review-security-deep on opus, the
  checkout's one other set on two models.
- `review-eval plan` on phase 17's change, against phase 16 merged with
  main, each from a build of its own tree, plans 43 components and 144
  cases, about 12.12 USD, where phase 17's own plans 42 and 141, about
  11.88 USD: persona-security-officer on its own, and persona-agent for
  the other seven personas.
- Merged with main, which holds phase 14 (#188) and plan 2611211544's
  phases 16 and 17 (#182, #187), from a clean build: the workspace's
  4,732 tests, clippy denying warnings, rustfmt, the srs gates, the
  scenario gate, `review-eval check` (242 cases, 75 components) and
  the cucumber scenarios `@ENG-21`, `@ENG-27`, `@ENG-28`, `@ENG-32` and
  `@ENG-34` pass: 5 scenarios, 80 steps. `mdsmith check .` passes once
  review-evaluation.md, at 301 lines merged, is wrapped back to 300.
- #188's review kept a nit: no test took a block whose Traces field
  names none through the derived defect. Its unit test now does, and
  fails when such a field reads as no field.
- The drift suite catches the 5 cases that inject a file the change
  touches, the plan grouped by its sections alone and the plan listing
  every component among them.
- `scripts/review-local.sh` against main approves: 9 of 9 agents
  consulted, no finding, 0.34 USD. It blocks only on the consent
  `tooling/review-eval/` needs, and its evaluation plans no component,
  since no reviewer component's text changed.

## Next

- The plan compares models as each file names them, so a consultant
  on the default and a component naming sonnet would plan apart, a
  suite more than needed; no set holds both today.
