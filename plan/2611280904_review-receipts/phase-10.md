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

Gate. A receipt whose result is changed or moved to another tree is
refused; a result bound to another entry, and a check with no result,
is a gap; each refusal and gap is counted.

Progress, 29 November 2026. Built: results are captures of each
check's Bash tool call, bound to their entry by the planned command,
and each refusal and gap is counted and audited. `check` refuses an
`own check` off the receipt's tree and compares an earlier receipt on
every entry and tree.

Ruling, 29 November 2026. The stakeholder chose, in the plan's
project thread, to bind the tree with a worktree match. It is recorded
at each planned check's tool call, before and after it (REC-27,
ADR-2611291647), and is pulled forward from M7. Two other options were
not taken: unbound until REC-20, or fresh checkouts changing LANE-05. The
choice takes about seven pull requests and lifts the rule in section
9.1 against a `PostToolUse` hook. Told so, the stakeholder kept it.

Progress, to 5 December: the tool call hooks record REC-27's worktree
matches, each within 15 to 45 ms of NFR-01's 150 ms. `make` binds by
them and REC-29's links; a continued subagent fails closed
(ADR-2612050835). Hooks installed, v0.2.0 locked.

Progress, 22 December: REC-27 and ASM-23 to ASM-25 are off `@pending`.
REC-28 and REC-29 stay `@pending`, as the review refused running them in
part. Their steps are at commit 9560f5d. Four rows need work first:

- A lock held past the hook budget loses the end observation: the store
  takes it and its hook order in one transaction (REC-28).
- After a device key replacement `make` reads no run (REC-29).
- Two rows block on the check's own run, so name no other (REC-29). A
  third needs a continued check's report to name the run beside it
  (commit 6226d40).

A fifth, the `-w-bg` recording's row, was wrong: ingest removes and counts
the harness account identifiers it holds (SEC-08, I6). The row now says so;
its step at 9560f5d needs a binding for that wording.

ENG-42 and ENG-44 name phase 11's token key, and ENG-44 phase 5's
review outcome, so both stay `@pending`.
