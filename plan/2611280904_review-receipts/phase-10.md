---
n: 10
title: "Make the receipt answer: captured results and the audit"
status: "🔳"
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

Progress, 29 November 2026. Built: each result is the capture of its
check's Bash tool call in the editing run's record, its pass or fail
from the tool result's structural `is_error`, bound to its entry by the
planned command, which names the entry's digest and which `check.sh`
holds the list's line to. The check may run as an unprivileged user in
a process tree of its own (phase 4's finding). `check` refuses an
`own check` off the receipt's tree, compares an earlier receipt on
every entry and tree, and audits each refusal and gap under
`result_receipt_refused` and `result_receipt_gap`.

Open. LANE-05 takes a result's tree from a worktree checkpoint
(REC-20), which is not built, so every capture is `unbound` and signed
as `claim`, and every check stays a gap. How the tree is bound waits
for the stakeholder. ENG-42's and ENG-44's scenarios name the token
key (phase 11), and ENG-44's runs the decision code over the review
outcome again (phase 5), so both stay `@pending` until those land. A
result bound to another entry is a gap, as ENG-44 says, not a refusal
as this phase's gate says.
