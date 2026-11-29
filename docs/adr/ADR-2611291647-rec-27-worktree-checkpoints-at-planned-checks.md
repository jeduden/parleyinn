---
id: ADR-2611291647
title: "REC-27: a worktree checkpoint at each planned check's tool call"
status: accepted
summary: >-
  ENG-29's record of a change to PRV-08. On the stakeholder's ruling of
  29 November 2026 (plan 2611280904, phase 10, option A), REC-27 records
  a worktree checkpoint before and after each tool call of a planned
  check, through PreToolUse, PostToolUse and PostToolUseFailure hooks
  installed for planned checks' tool calls only, which write nothing to
  the agent. PRV-08 gains one sentence: such a hook observation keeps
  only REC-27's structural fields. No invariant's words change. The
  security reviewer is the stakeholder, `jeduden`.
---
# ADR-2611291647: a worktree checkpoint at each planned check's tool call

## Context

ENG-42 signs a result receipt over the own-check results of a commit.
LANE-05 makes a result an own check only when its tree is known: the
latest worktree checkpoint plus the edits recorded since. REC-20's
worktree checkpoints come in M7, so until then every planned check's
tree is `unbound` and every result a receipt carries counts as `claim`.

On 29 November 2026 the stakeholder chose option A of plan 2611280904's
phase 10: pull a narrow worktree checkpoint forward from M7, taken at
each planned check's tool call, so its result can be bound to a tree.
LANE-05 stays as it is.

Recording at a tool call needs hooks ParleyInn did not install. On 11
October 2026 the stakeholder ruled that it installs only the hooks
through which it writes to an agent (OQ-51 (b), [ADR-2610112209][s1]).
The harness shows some hooks' output where the model reads it. A
`PostToolUse` hook's `additionalContext` is one (ASM-02).

I2 lets a hook observation count as trusted only as PRV-08 allows. So
ENG-29 guards PRV-08 ([ADR-2611152235][guard]). A change to it lands
only with an accepted record of a named human security reviewer's
approval.

[s1]: ADR-2610112209-invariants-after-s1-s3.md
[guard]: ADR-2611152235-eng-29-guards-the-closed-paths.md

## Decision

- REC-27 (P1, verified by test, tracing I1 and I6): before and after
  each tool call of a planned check, ParleyInn records a worktree
  checkpoint as a structural hook observation of the call's tool-use
  id, the commit, its tree and the worktree match (`matches`, `differs`
  or `unknown`), read inside the core within SEC-18 and the hook budget.
  What cannot be decided, and a call run in the background, records
  `unknown`, never `matches`, counted and audited. A result is bound to
  a tree only when one checkpoint before its call and one after it both
  say `matches` for the same commit and tree.
- §9.1 installs `PreToolUse`, `PostToolUse` and `PostToolUseFailure`
  for planned checks' `Bash` calls only. Their hook handlers write no
  output, nothing on stderr, and exit 0 on every path: no context, no
  permission decision and no changed tool input. Every other call still
  gets no such hook, for ASM-02's reason. OQ-51 (b) notes the exception.
- PRV-08 gains one sentence: "A tool call's hook observation MUST keep
  only REC-27's structural fields, never the command, a path, a branch
  name or the tool response."
- NFR-01 gives the three hooks 150 ms at p95, as `SessionStart` has.
- The domain model gains the **worktree match** under Worktree
  checkpoint and the **planned check** under Check; its Hook and
  Tool-use id entries name the new hooks.

### Security analysis (author)

This is the author's analysis for the security reviewer, not the
review itself.

| Risk                                                     | What answers it                                                                                      |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| the new hooks become a path to the model                 | no output, nothing on stderr and exit 0 on every path (§9.1, REC-27); ASM-02 must hold for all three |
| a hook answer changes what the tool call does            | no permission decision and no tool input; an empty `PreToolUse` answer leaves the harness's own flow |
| model-written text enters the record as trusted          | only REC-27's structural fields are kept, never the command, a path, a branch name or the response   |
| a forged or misread state raises a result to `own check` | `unknown` never counts as `matches`, and binding needs both checkpoints to match the same tree       |
| the read reaches outside the worktree                    | the read stays inside the core within SEC-18's roots: no socket, no program start (I4)               |
| a slow read slows the agent                              | the 150 ms hook budget; past its deadline the state is `unknown` and the call proceeds (I9)          |
| a call only looks like a planned check's                 | it gains a checkpoint at most; which results a receipt carries stays ENG-42's, not the hook's        |

## Alternatives

- **Wait for REC-20 in M7.** Every receipt's result stays `claim`
  until then: the option the stakeholder did not choose.
- **Derive the tree from the transcript alone.** The transcript does
  not record edits made outside the agent's tools, so the tree would
  rest on what the agent chose to show.
- **A `PostToolUse` hook on every call.** Each call would pay the hook
  budget, and every call's input would pass the core for no result.
- **Keep the command in the observation.** It is model-written text,
  and the transcript's tool call already carries it under its own class.

## Consequences

- REC-27's scenario stays `@pending` until recordings on a supported
  Claude Code release show that the three hooks, answering with no
  output and exit 0, put nothing where the model reads it, that
  `PostToolUseFailure` fires for a failed call, and that their harness
  timeouts are their own (ASM-02, ASM-10, §12.2).
- REC-26 holds the three hooks' inputs to recorded shapes, so a
  `PostToolUseFailure` input gets the empty answer as format drift until
  one is recorded.
- Installing the hooks in this repository's own harness settings is a
  path the stakeholder owns, and asks for consent when it lands.
- A later change to PRV-08 needs an accepted record and the
  stakeholder's comment, as before.

## Approval

The stakeholder, `jeduden`, is the named security reviewer ENG-29 asks
for, as ADR-2611152235 records. The approval of this record is the
stakeholder's comment on the pull request that lands it, which the
review holds the change to. It binds to the change in that pull
request, not to a later one, and can be checked apart from this record.
