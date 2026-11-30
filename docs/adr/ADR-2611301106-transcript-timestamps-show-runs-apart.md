---
id: ADR-2611301106
title: "Transcript timestamps may show two runs' tool calls apart for LANE-05's binding"
status: proposed
summary: >-
  REC-27 binds a planned check's result to its commit's tree only when
  no other tool call of any run in that worktree ran between its two
  worktree matches. Across runs nothing structural orders tool calls,
  so this record proposes that their transcript timestamps may show two
  calls apart. A wrong or changed timestamp can then raise a result from
  unbound to own check, and parinn verify cannot catch a changed one.
---
# ADR-2611301106: transcript timestamps may show two runs' tool calls apart

Proposal. This record proposes option (a) below. It stays `proposed`
until the stakeholder rules on it.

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

What remains is each line's **transcript timestamp**: the line's
`timestamp`, kept as metadata outside the chained header (REC-12). The
model calls it no structural field and never trusted.

[rec27]: ADR-2611291647-rec-27-worktree-matches-at-planned-checks.md

## Decision

- **(a)** A tool call of another run counts as between a check's two
  worktree matches unless its transcript timestamps show it answered
  before the check's call or called after the check's result. A call
  with no transcript timestamp, or no tool result, counts as between
  them. Transcript timestamps still order no event (REC-12). They only
  show two calls apart for LANE-05's binding.
- LANE-05 derives the evidence class from structural fields and, for
  REC-27's comparison across runs, transcript timestamps. REC-27 states
  the rule and its weakness in one sentence each.
- The model's **transcript timestamp** in
  `docs/domain-model/harness-facts.md` says what it is trusted for: only
  to show two runs' tool calls apart in REC-27's binding.

### What this trusts

A wrong or changed transcript timestamp can raise a result from
`unbound` (a `claim`) to `own check`. A harness writing a wrong time
could do it, and so could whoever can change a transcript before it is
ingested. A transcript timestamp lies outside the chained header, so
`parinn verify` cannot catch a timestamp changed after recording. The
result receipt still caps the class at `own check` (ENG-42). A witness
check (OWN-18) or a CI attestation stays the stronger evidence.

## Alternatives

- **(b) Count every call of every other run as between them.** The
  record holds every run this node ever ingested. On any node with a
  second run that made a tool call, nearly every result would stay
  `unbound`. That comes close to leaving every result `unbound` until
  REC-20, which the stakeholder did not choose.
- **(c) Record a structural order of every call.** A hook observation
  at every tool call would order calls across runs by the device seat's
  `seq`. REC-27 records nothing for a call that is no planned check, and
  the hook budget would be paid on every call.

## Consequences

- REC-27's scenario has rows for the rule. A call of another run shown
  apart by its timestamps leaves the result bound, and so does one
  called after the check's result. A call with no transcript timestamp
  leaves it `unbound`, and one whose timestamps were changed to show it
  apart leaves it bound.
- If the stakeholder chooses (b) or (c), REC-27, LANE-05 and the model
  change back in one pull request; `make`'s comparison across runs is
  one function.
- Recording each session's resolved worktree root when its binding is
  taken would narrow the runs compared. It is a follow-up.
