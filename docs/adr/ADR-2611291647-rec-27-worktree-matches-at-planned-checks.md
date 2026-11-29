---
id: ADR-2611291647
title: "REC-27: a worktree match at each planned check's tool call"
status: accepted
summary: >-
  ENG-29's record of a change to PRV-08. On the stakeholder's choice of
  29 November 2026 for plan 2611280904's phase 10, REC-27 records a
  worktree match before and after each Bash tool call of a planned
  check, through PreToolUse, PostToolUse and PostToolUseFailure hooks
  matched to Bash, which write nothing to the agent and record nothing
  for any other call. LANE-05 gains a clause that binds a planned
  check's result to its commit's tree by those matches. PRV-08 gains one
  sentence: such a hook observation keeps only REC-27's structural
  fields. No invariant's words change. The security reviewer is the
  stakeholder, `jeduden`.
---
# ADR-2611291647: a worktree match at each planned check's tool call

## Context

ENG-42 signs a result receipt over the own-check results of a commit.
LANE-05 makes a result an own check only when its tree is known: the
latest worktree checkpoint plus the edits recorded since. REC-20's
worktree checkpoints come in M7. Until then every planned check's tree
is `unbound`, and every result a receipt carries counts as `claim`.

The stakeholder chose, on 29 November 2026 in the plan's project
thread, to pull a narrow record forward from M7 for [phase 10][phase].
It is a worktree match, taken at each planned check's tool call. Its
result can then be bound to its commit's tree.

Recording at a tool call needs hooks ParleyInn did not install. On 11
October 2026 the stakeholder ruled that it installs only the hooks
through which it writes to an agent (OQ-51 (b), [ADR-2610112209][s1]).
The harness shows some hooks' output where the model reads it. A
`PostToolUse` hook's `additionalContext` is one (ASM-02).

I2 lets a hook observation count as trusted only as PRV-08 allows. So
ENG-29 guards PRV-08 ([ADR-2611152235][guard]). A change to it lands
only with an accepted record of a named human security reviewer's
approval.

[phase]: ../../plan/2611280904_review-receipts/phase-10.md
[s1]: ADR-2610112209-invariants-after-s1-s3.md
[guard]: ADR-2611152235-eng-29-guards-the-closed-paths.md

## Decision

- REC-27 (P1, verified by test, tracing I1, I2, I4, I6 and I9): before and
  after each `Bash` tool call of a planned check, ParleyInn records a
  worktree match. It is a structural hook observation of the call's
  tool-use id, the commit, its tree and whether the worktree matches
  that commit (`matches`, `differs` or `unknown`). It is read inside
  the core within the hook budget. SEC-18 governs where the read starts
  and stays, and a symbolic link inside the worktree is hashed as its
  target text, never followed. It covers tracked and non-ignored
  untracked files, so a change to an ignored file is not seen. What
  cannot be decided, and a call run in the background, records
  `unknown`, never `matches`, counted and audited. A side of the call
  with no worktree match, or more than one, leaves its result
  `unbound`. A `Bash` call counts as a planned check's only when its
  `command` equals exactly the command `parinn result-receipt plan`
  gives for an entry of the default branch's list of checks, its entry
  digest included.
- A worktree match is no worktree checkpoint: it carries no branch and
  no diff. Worktree checkpoint keeps REC-20's meaning, so hand-back,
  OWN-28's retry and a hunk's ambiguity still rest on REC-20's. The
  domain model defines the worktree match once, in
  `docs/domain-model/git-and-forge.md` under its own entry, after
  Worktree.
- LANE-05 changes. Its tree stays the latest worktree checkpoint plus
  the edits recorded since, and gains one clause: a planned check's
  result is bound to its commit's tree when the worktree matches before
  and after its tool call both say `matches` for that commit and tree.
  No other tool call of any run in that worktree, a sibling subagent's
  included, may be recorded between them, and none run in the background
  may still be running. Otherwise it is
  `unbound`. Without the clause, LANE-05 would read a planned check's
  tree only from REC-20's checkpoints, which come in M7, and REC-27
  would bind nothing. REC-27 states the same rule.
- §9.1 installs `PreToolUse`, `PostToolUse` and `PostToolUseFailure`
  with the matcher `Bash`. The harness starts their hook handlers on
  every `Bash` call. For a call that is no planned check, a handler
  records nothing, writes nothing and exits at once, reading no
  worktree. Each handler writes no output, nothing on stderr, and exits
  0 on every path: no context, no permission decision and no changed
  tool input. No other tool gets such a hook, for ASM-02's reason.
  None of the three is installed until ASM-02's recordings show their
  empty answer with exit 0 puts nothing where the model reads it.
  OQ-51 keeps its 11 October text and gains a dated amendment naming
  them.
- PRV-08 gains one sentence: "A tool call's hook observation MUST keep
  only REC-27's structural fields and, as every hook observation does,
  the harness session and run it belongs to, never the command, a path,
  a branch name or the tool response."
- NFR-01 gives the three hooks 150 ms at p95, as `SessionStart` has.
- The model also gains the **planned check** under Check. Its Harness,
  Hook and Tool-use id entries name the new hooks.
- §12.2 places REC-27, ENG-42, ENG-44 and LANE-05's new clause in M1.

### Security analysis (author)

This is the author's analysis for the security reviewer, not the
review itself.

| Risk                                                     | What answers it                                                                                         |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| the new hooks become a path to the model                 | no output, nothing on stderr and exit 0 on every path (§9.1, REC-27); ASM-02 must hold for all three    |
| a hook answer changes what the tool call does            | no permission decision and no tool input; an empty `PreToolUse` answer leaves the harness's own flow    |
| model-written text enters the record as trusted          | only REC-27's structural fields are kept, never the command, a path, a branch name or the response      |
| a forged or misread state raises a result to `own check` | `unknown` never counts as `matches`; binding needs one match each side, both `matches`, nothing between |
| the read reaches outside the worktree                    | inside the core within SEC-18's roots, no symbolic link followed, no socket, no program start (I4)      |
| a slow read slows the agent                              | the 150 ms hook budget; past its deadline the state is `unknown` and the call proceeds (I9)             |
| every `Bash` call now starts a hook handler              | a call that is no planned check reads no worktree, records nothing and exits at once                    |
| a call only looks like a planned check's                 | it gains a worktree match at most; which results a receipt carries stays ENG-42's, not the hook's       |

## Alternatives

- **Wait for REC-20 in M7.** Every receipt's result stays `claim`
  until then: the option the stakeholder did not choose.
- **Derive the tree from the transcript alone.** The transcript does
  not record edits made outside the agent's tools, so the tree would
  rest on what the agent chose to show.
- **A worktree match at every tool call.** Each call would pay a
  worktree read within the hook budget, and the record would gain an
  observation of every call. Here a call that is no planned check pays
  only the handler's start: no worktree read and no record.
- **Call it a worktree checkpoint.** One name would then mean two
  events, one with a diff and one without, and hand-back or a retry
  could land on one that holds no diff.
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
