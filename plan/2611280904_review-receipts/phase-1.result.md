---
n: 1
title: "Specify the result receipt, its requirements and its decision record"
status: "✅"
result: true
summary: >-
  The result receipt is a third receipt kind in the model, signed by the
  editing node's device key or token key. ENG-42 to ENG-45 land with
  their scenarios @pending, §9.5 gains parinn result-receipt
  plan|make|check, OQ-32 the GitHub action, and ADR-2611290100 is
  proposed. The plan now puts the first cut and a first release next.
---
# Phase 1 handoff

## Done

- The model: `record.md` names the result receipt as a third receipt
  kind; `git-and-forge.md` defines it beside the CI attestation, which
  it is not; `seats-and-keys.md` says the device key and the token key
  sign it; the hub counts the GitHub action among the packaging words.
- The requirements: ENG-42 (the receipt, `plan` and `make`, its key and
  domain tag, §1.2's reuse rule), ENG-43 (the GitHub action as a stable
  interface), ENG-44 (the check, with no network, no agent and no model
  credential), ENG-45 (the checks and the review again after every
  landing). ENG-16 says which checks an accepted receipt may answer.
- Deviation: ENG-21 and ENG-28 keep their words. The ruling on "a
  reviewer other than its author" is not made, so ENG-44 counts the
  review outcome a receipt carries as the pull-request author's own
  word, and the ADR states the question. Their bound scenarios stay as
  they are; the ruling lands in both before phase 7.
- The scenarios: `features/result-receipt.feature` holds ENG-42 to
  ENG-45, each `@pending`, since `engineering.feature` would pass its
  500 lines; ENG-16's pending scenario gains one step.
- The plan: the first cut (phase 2) and the action with the first
  release (phase 3) come before the trials, as the stakeholder asked
  to dog-food it as soon as possible.

## Verified

- `mdsmith check .` passes.
- The scenario gate and the srs gates pass; the count of ENG
  requirements is 43.
- The domain-model agent's five findings are fixed: the definition
  names the default branch's checks and the executable, the chain is
  "the earlier result receipt it names", and an issue is a forge issue.

## Next

- Phase 2, the first cut: `parinn result-receipt plan|make|check` in
  an isolated `PARINN_HOME`, the check script template, and a drift
  case that a receipt with one changed byte fails.
