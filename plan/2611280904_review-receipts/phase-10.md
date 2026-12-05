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

Progress, 29 November 2026. Built: each result is the capture of its
check's Bash tool call in the runs its node recorded, its pass or fail
from the tool result's structural `is_error`, bound to its entry by the
planned command, which names the entry's digest and which `check.sh`
holds the list's line to. The check may run as an unprivileged user in
a process tree of its own (phase 4's finding). `check` refuses an
`own check` off the receipt's tree, compares an earlier receipt on
every entry and tree, and audits each refusal and gap under
`result_receipt_refused` and `result_receipt_gap`.

Ruling, 29 November 2026. The stakeholder chose, in the plan's
project thread, to bind the tree with a worktree match. It is recorded
at each planned check's tool call, before and after it (REC-27,
ADR-2611291647), and is pulled forward from M7. Two other options were
not taken. One left every result unbound until REC-20. The other ran
each check in a fresh checkout and would have changed LANE-05. The
choice takes about seven pull requests and lifts the rule in section
9.1 against a `PostToolUse` hook. Told so, the stakeholder kept it.

Progress, the hook handler. The tool call hooks record REC-27's
worktree matches of a planned check's call, its command exactly
`plan`'s for an entry of the default branch's list; an `unknown` is
audited. The benchmarks `hook_pre_tool_use_planned_check` and
`hook_post_tool_use_planned_check` time each handler over NFR-01's
generated worktree of 3,000 tracked files and 32 MiB, the match
included: about 15 to 45 ms of NFR-01's 150 ms on a fresh home, a floor
of NFR-01 (ENG-15).
Now recorded: `PostToolUseFailure`.

Progress: `make` binds by REC-27's worktree matches and REC-29's
links (ADR-2611301106, ADR-2612031005). ADR-2612050835 closes OQ-60,
failing closed: a continued subagent's parent link names no tool call,
and its run holds a background call. All stay `@pending`. Open:
2.1.337's `api-request-blob` copies of `tool_use` leave results
`unbound`.

ENG-42's and ENG-44's scenarios name the token key of phase 11. ENG-44's
also runs the decision code over the review outcome again, in phase 5.
So both stay `@pending` until those phases land.
