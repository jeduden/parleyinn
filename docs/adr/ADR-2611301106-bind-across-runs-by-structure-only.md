---
id: ADR-2611301106
title: "LANE-05's binding orders another run's tool calls by the record's structure only"
status: accepted
summary: >-
  REC-27 binds a planned check's result to its commit's tree only when
  no other tool call of any run in that worktree ran between its two
  worktree matches. Across runs only the record's structure may order
  tool calls, never transcript timestamps, which can be edited like
  any transcript line. Until a structural link orders them, any tool
  call of another run leaves the result unbound, and make reports it
  for its check to be run again.
---
# ADR-2611301106: another run's tool calls are ordered by structure only

Amended by [ADR-2612031005][amended].

[amended]: ADR-2612031005-structural-links-for-a-clean-result.md

Accepted on the stakeholder's ruling of 30 November 2026. This record
first proposed transcript timestamps, option (b) below. The
stakeholder rejected it: "we need to detect clean vs unclean runs. if
the run is unclean. the agent needs to produce a clean one." Their
reason is that a timestamp can be changed. The front matter's closed
set of statuses has no `rejected`, so the record keeps its id and
states the decision taken.

## Context

[ADR-2611291647][rec27] lets REC-27 bind a planned check's result to its
commit's tree. The binding needs exactly one worktree match before the
check's tool call and one after it. It also needs that no other tool
call of any run in that worktree ran between them, and that none run in
the background is still running (LANE-05).

Within the run that made the call, its writer's log orders the calls
by `seq` (REC-12). Across runs, nothing structural orders them. Each
run has its own writer and its own `seq`. Worktree matches are recorded
only at planned checks' calls, so they order no other call. The record
also holds no run's resolved worktree, so every run this node ingested
counts as in that worktree.

Two links would order some of them. A subagent run could be tied to
its parent run's Agent tool call by tool-use id, and a tool call run in
the background to the transcript line in which the harness announces
its end. A subagent run's hook observations would also need its agent
id, so its worktree matches name its own run. The record holds each
only as text, or not at all, never as a structural field (PRV-01,
PRV-08).

[rec27]: ADR-2611291647-rec-27-worktree-matches-at-planned-checks.md

## Decision

- **(a)** Any tool call of another run this node ingested counts as
  between a check's two worktree matches, so its result is `unbound`.
  Within the check's run, `seq` alone orders the calls.
- `parinn result-receipt make` signs an `unbound` result as `claim`,
  names its check on stderr with why, never its command, which
  `parinn result-receipt plan` gives (I2), and
  audits and counts it under `result_receipt_unbound` (ENG-42, I6).
  The agent runs that check again, alone, for a clean result.
- Transcript timestamps stay no structural field and never trusted
  (REC-12). The model's **transcript timestamp** says so again.
- OQ-59 names the two missing links. Each needs a structural field
  under PRV-08, so an ADR under ENG-29.

## Alternatives

- **(b) Show two runs' calls apart by their transcript timestamps.**
  A call of another run would count as between unless its timestamps
  showed it answered before the check's call or called after its
  result. The stakeholder rejected it: a transcript timestamp lies
  outside the chained header, so whoever can change a transcript could
  raise a result from `unbound` to `own check`, and `parinn verify`
  could not catch it.
- **(c) Record a structural order of every call.** A hook observation
  at every tool call would order calls across runs by the device
  seat's `seq`. REC-27 records nothing for a call that is no planned
  check, and the hook budget would be paid on every call.

## Consequences

- On a node with a second ingested run that made a tool call, nearly
  every planned check's result is `unbound` until OQ-59's links exist.
  Each one is reported for its check to be run again.
- Today a subagent run or a background call that ended before the
  check leaves its result `unbound`, as any other run's call does.
  REC-27's scenario outline lists both as `bound` in its second
  Examples table, "bound once the record links them structurally
  (OQ-59)", tagged `@pending` until those links are recorded. Its first
  Examples table keeps a subagent run open during the check, a
  background call whose end the harness has not yet announced and
  another harness session in the worktree as `unbound`.
- Recording each session's resolved worktree root when its binding is
  taken would narrow the runs compared. It is a follow-up.
