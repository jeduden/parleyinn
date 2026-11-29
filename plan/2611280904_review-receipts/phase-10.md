---
n: 10
title: "Make the receipt answer: captured results and the audit"
status: "🔲"
result: false
---
# Phase 10: make the receipt answer

Added on 29 November 2026 after the first audit of this plan: phase 2's
list of what stays open had no phase that owns it. It runs before phase
5. Until it lands every check in a receipt is a gap.

Goal. Close ENG-42 and ENG-44 so a verified receipt can answer a check:

- Each result is a capture of the check's run, bound to the commit's
  tree and to its entry in the default branch's list, not a claim read
  from a results file.
- `check` counts a refusal and a gap in the audit log and in a counter
  (I6), not only in the report and on stderr.
- An earlier receipt is compared on every entry of the list, not only
  those answered on the same tree.
- ENG-42 and ENG-44 come off `@pending`, bound in
  `tooling/scenario/tests/bdd/`.

Not here: the review outcome (phase 5), the token key (phase 11) and
the ENG-21 ruling (phase 7).

Model. Opus, high effort: the binding rules decide what a receipt
proves, and a miss weakens it without a failing test.

Risk. Security-sensitive (I2, I6, I8). Paths: the `parinn` and `key`
crates, `features/result-receipt.feature`, `tooling/drift/src/cases.rs`
for each check of the repository's records (ENG-27). A scenario file
past the ENG-34 size list needs the stakeholder's consent comment.

Gate. A receipt whose result is changed, moved to another tree or bound
to another entry is refused; a check with no capture is a gap; each
refusal and gap is counted.
