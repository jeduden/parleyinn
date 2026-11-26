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
- Merged with phase 14, phase 16 and main, from a clean build: the
  workspace's 4,653 tests, clippy denying warnings, rustfmt, the srs
  gates, the scenario gate, `review-eval check` (242 cases, 75
  components), `mdsmith check .` and the cucumber scenarios `@ENG-21`,
  `@ENG-27`, `@ENG-28`, `@ENG-32` and `@ENG-34` pass: 5 scenarios, 77
  steps.
- The drift suite catches the 5 cases that inject a file the change
  touches, the plan grouped by its sections alone and the plan listing
  every component among them.
- `scripts/review-local.sh` against phase 14's final head: the agents
  approve, 9 of 9 consulted, 0.34 USD, with two nits. A consultant
  naming its own model went unproven in model_of's unit test, which now
  holds one that fails without the guard; plan 2611211544's phase 17,
  which the spec cites, is not on main yet. It blocks only on the
  consent `tooling/review-eval/` needs. Its evaluation plans no
  component, since no reviewer component's text changed.

## Next

- The plan compares models as each file names them, so a consultant
  on the default and a component naming sonnet would plan apart, a
  suite more than needed; no set holds both today.
