---
id: ADR-2612031005
title: "Five structural facts and a hook order let REC-27 prove a result clean"
status: accepted
summary: >-
  ENG-29's record of a change to PRV-08. On the stakeholder's choice
  of 1 December 2026, the record gains five structural facts so that a
  planned check run again once the agent's other work is done binds to
  its commit's tree: the worktree digest of each harness session's
  start observations, its end through a `SessionEnd` hook, a subagent
  run's parent tool call, a background call's completion event, and
  the `agent_id` of a tool call's hook observation. A hook order,
  taken as each hook fires, orders start observations, end
  observations and worktree matches across harness sessions. REC-29
  binds only what these prove, and a missing link still leaves the
  result unbound. No invariant's words change. The security reviewer
  is the stakeholder, `jeduden`.
---
# ADR-2612031005: five structural facts let REC-27 prove a result clean

Amended by [ADR-2612050835][amended].

[amended]: ADR-2612050835-a-continued-subagent-orders-nothing.md

## Context

[ADR-2611301106][bind] binds a planned check's result to its commit's
tree only when the record's structure shows that no other tool call
ran between its two worktree matches. Transcript timestamps never
count: the stakeholder ruled that they can be changed, and that the
agent must produce a clean run when one is unclean. Today nothing
structural orders another run's tool call against the check. So on a
node with a second ingested run, every result is `unbound`, and
running the check again changes nothing. OQ-59 names the missing links.

On 1 December 2026 the stakeholder chose to record four facts as
structural fields, in one record and one pull request. Then "run it
again once your other work is done" gives a clean result. A fifth
was added the same day: without the hook input's `agent_id`, a
subagent's worktree match would name its harness session's main run,
and its own planned check would stay unbound.

Each fact is a structural field of a hook observation or of a
transcript line. I2 lets a hook observation count only as PRV-08
allows, and ENG-29 guards PRV-08 ([ADR-2611152235][guard]). This
record is the ADR that change needs; the stakeholder accepted it on
3 December 2026 (see Approval).

The recordings of Claude Code 2.1.296 under `testdata/claude-code`
back each fact, with four findings that shape the decision:

- **A held observation does not land in hook order.** REC-19 holds a
  hook observation at its transcript's ingest marker. The MCP server
  appends it to the main run's run seat, or `parinn ingest` appends it
  to the device seat, each in the order it reads transcripts. So no
  writer's log orders two harness sessions' observations by when their
  hooks fired.
- **A `queue-operation` line carries typed text.** Every print-mode prompt is
  written first as a `queue-operation` `enqueue` line whose `content` is the
  typed prompt (line 1 of each recorded transcript). A typed prompt that begins
  `<task-notification>` would give a `queue-operation` line of the same shape as
  the harness's own. The marks that tell them apart are on the background-end
  line, the `user` line that follows: `promptSource` `system` and `origin.kind`
  `task-notification`, which no typed or SDK line in the recordings carries.
- **A background-end line can be interim.** In the `-w-bg` recording a
  background subagent's line says it "stopped with background work of its own
  still running" and may notify again. Another one's `queue-operation` line was
  later removed, and no `user` line carried it.
- **A `SessionEnd` input is recorded**, in eleven flows. Three flows
  end with none (`directories`, `subagent-compaction`,
  `compaction-during-background`), and ASM-10 already says a `Stop`
  handler's timeout keeps it from starting.

[bind]: ADR-2611301106-bind-across-runs-by-structure-only.md
[guard]: ADR-2611152235-eng-29-guards-the-closed-paths.md

## Decision

- **The worktree digest (REC-28).** Each start observation of a
  harness session (its `SessionStart` hook observation) and each
  worktree match keeps the worktree digest of the worktree its `cwd`
  resolves to. That is LANE-02's keyed digest of the worktree's
  resolved root path, under a secret derived from the device key, with
  that key's fingerprint, never the path. A `cwd` in no worktree keeps
  none. A harness session counts as in another worktree only when
  every start observation of it keeps a digest made under the check's
  device key that differs from the check's worktree match's.
- **The end observation (REC-28, §9.1).** A `SessionEnd` hook,
  installed under REC-27's conditions, records the harness session's
  end observation. It keeps no field of its input but the harness
  session, never `reason`. Its handler writes no output, nothing on
  stderr, and exits 0 on every path, failing open (I9).
- **The hook order (REC-28).** Each start observation, end observation
  and worktree match keeps its hook order: its place among the hook
  observations this node's hook handlers recorded, taken under one lock
  across the home's processes while its hook runs, increasing and never
  reused. Hook order, not the place an observation lands, orders them
  across harness sessions. One without a hook order orders nothing.
- **The parent link names its parent's tool call (REC-02).** Ingest
  keeps, as structural fields of the tool result of an `Agent` tool
  call, the agent id its `toolUseResult` names and whether the harness
  ran the call in the background (`isAsync`). The subagent run whose
  harness agent id that is then has a parent link naming the call by
  its tool-use id. A link that two tool results or two runs claim names
  no call.
- **The completion event (REC-28, PRV-01).** A background-end line, which the
  harness writes when a call run in the background ends (Claude Code: a `user`
  line with `promptSource` `system` and `origin.kind` `task-notification`),
  records a structural completion event of the tool-use id named in the line's
  opening field, which precedes any text the model wrote. Neither a
  `queue-operation` line nor any other line records one.
- **The `agent_id` (REC-27, PRV-08).** A tool call's hook observation
  keeps the hook input's `agent_id` when present. The worktree match of
  a subagent's call then names its own run, not its harness session's
  main run.
- **What binds (REC-29).** Another run's tool call counts as between the check's
  worktree matches unless the record shows one of: (1) its harness session is in
  another worktree; (2) its harness session did not run between the matches: by
  hook order, its latest start or end observation before the first match is an
  end, or it has none and a start after the second, and no start of it lies
  between; (3) its run and the check's descend through parent links from one
  run, in whose run seat's writer the tool call each descends from, or the
  check's own call, is answered before the other is made. A foreground `Agent`
  call is answered by its tool result, a background call by its completion
  event. Whatever else holds, a call run in the background with no completion
  event still runs. A run reached through a parent link counts only when it, and
  every run below it, holds no call run in the background, so an interim
  background-end line ends nothing. A run's tool calls are ordered by `seq`
  only within one writer, so a call of the check's run, or of the run both
  descend from, in another writer counts as running between the matches; a run
  reached through a parent link is ordered by the call it descends from.
- **PRV-08 changes.** Five of its sentences change, and its length stays
  at 50 lines. Its first sentence on a `user` line now begins "A
  transcript line MUST be classified `user` only when it contains text
  typed at the harness's own input, within PRV-15's limits;…". Its
  second reads "A line MUST be classified `user` only when it marks its
  prompt as the harness's own input, not one the harness wrote
  (`promptSource` `typed` or `sdk`, not `system`, on Claude Code
  2.1.296); a line marked `system` MUST be untrusted `harness_text`."
  It drops "notice", which the model keeps for the opt-in notice, and
  classifies every line as before; a background-end line is such a
  line. Its sentence on a `UserPromptSubmit` observation ends "…; a
  hook input without a `prompt_id` keeps none; a tool call's hook
  observation MUST keep only REC-27's and REC-28's structural fields,
  and an end observation only REC-28's, each with its harness session
  and run, never the command, a path, a branch name or the tool
  response." Its sentence on a prompt match reads "Each prompt match
  MUST be recorded as a structural event naming the `user` event and
  its `prompt_id`, so trust derives from the record alone (I10); purge
  erases prompt commitments as SEC-31 says." Its last sentence reads "A
  structural event that ingest derives from a transcript line, such as
  a compaction, a prompt match or a completion event (REC-28), MUST be
  trusted only for its sanitized structural fields (PRV-06)." Two of
  these only name the model's concepts: the harness's own input and
  the prompt match. REC-27 adds the `agent_id` to its fields, and
  REC-28 names the worktree digest and the hook order and keeps the
  path and `reason` out. PRV-08 restricts no `SessionStart`
  observation's fields today, and does not start to: REC-28 gives the
  start observation a digest, never a path. The agent id a tool result
  names is a structural field under REC-02.
- **Three assumptions.** ASM-23: a harness session makes no tool call before its
  `SessionStart` hook returns, or after its `SessionEnd` hook starts, except
  calls run in the background, and a `SessionEnd` hook that writes nothing and
  exits 0 puts nothing where the model reads it. ASM-24: a foreground subagent's
  tool calls lie between its parent's `Agent` call and that call's tool result,
  except calls run in the background, and its tool hook inputs carry its
  `agent_id`. ASM-25: only the harness writes a background-end line, and its
  opening fields come before any text the model wrote.
- **Names.** The model gains the start observation and end observation of a
  harness session, the hook order, the worktree digest, the background-end line
  and the completion event; neither "notification" nor "notice" names a
  ParleyInn concept here, as the model keeps them for a person's notification
  and the opt-in notice. The parent link gains its parent's tool call.
- OQ-59 is closed by this record.

### What an attacker who edits a transcript can and cannot do

| Attacker                                               | Can                                                                                                             | Cannot                                                                                                              |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| edits a transcript before ingest (R8)                  | forge a tool result's agent id or a background-end line, so a run looks linked or a background call looks ended | anything new: the same edit already forges the check's own `is_error`, which LANE-05 rests on                       |
| edits a recorded event's structural field after ingest | nothing unseen                                                                                                  | go unseen: every new field lies inside the event's commitment, so `parinn verify` reports it                        |
| edits a transcript timestamp                           | nothing: REC-29 reads none                                                                                      | raise a result, as ADR-2611301106's option (b) would have let it                                                    |
| types background-end text at the prompt (R1)           | add a `queue-operation` line and a `user` line carrying it                                                      | record a completion event: only `promptSource` `system` with its `origin` records one                               |
| runs a hook handler with an input it made (R8)         | forge an end observation, a start observation in another worktree, or a worktree match                          | make content trusted or reach the model; a hook observation counts only for its structural fields, as PRV-08 allows |
| deletes or withholds a hook input or line              | nothing useful                                                                                                  | raise a result: a missing start, end, link, background-end line or hook order leaves it `unbound`                   |
| reads a segment off this node                          | see that two harness sessions share a worktree                                                                  | learn its path: the digest is keyed by a secret off every segment, backup and export (LANE-02)                      |

So the change is no weaker than REC-27's worktree match, which an R8
process can forge the same way. While any run leaves R3 or R8 open,
which is every run until OQ-40, a result receipt's `own check` rests
on hook observations and transcript lines that a process of the OS
user could have forged before ingest. It detects an unclean run among
agents that do not forge the record, and it catches a later edit of
the record; it does not stop a forger. Only a sandbox, or OQ-40's
signing key, does.

### Security analysis (author)

This is the author's analysis for the security reviewer, not the
review itself.

| Risk                                                        | What answers it                                                                                                             |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| the `SessionEnd` hook becomes a path to the model           | no output, nothing on stderr, exit 0 on every path; not installed until a `SessionEnd` recording backs ASM-23               |
| a hook observation keeps model-written text or a path       | PRV-08 limits a tool call's hook observation and an end observation to REC-27's and REC-28's fields; a digest, never a path |
| typed text records a completion event                       | only a background-end line's marks record one (ASM-25); the `queue-operation` line never does                               |
| model text inside a background-end line names another call  | the tool-use id is read only from the line's opening field, before the model-written summary                                |
| an interim background-end line ends a subagent that runs on | a subagent run counts as answered only when it and every run below it hold no background call                               |
| a continued subagent writes after its parent's result       | ASM-24 must record it before REC-29 ships; a second tool result naming its agent id leaves no link                          |
| a held observation lands out of hook order                  | hook order is taken while the hook runs; one without it orders nothing                                                      |
| a key change makes two digests of one worktree differ       | a digest under another device key never counts as differing                                                                 |
| two paths to one worktree give two digests                  | the digest is of the resolved root path; one that cannot be resolved keeps none and counts as same                          |
| a crashed harness session never ends                        | it stays open, its worktree's results unbound, until it is resumed and ends again                                           |
| an `ingested` run with no start observation                 | it counts as in every worktree and open, so it still leaves results `unbound`                                               |

## Alternatives

- **Order by the place in the device seat's log.** The stakeholder's
  wording. A held observation lands where ingest reads its transcript,
  not when its hook fired (REC-19), so that place orders nothing across
  harness sessions. Appending each observation to the device seat as
  its hook fires would also work, but it changes REC-19 for every hook
  and doubles what the session binding keeps.
- **Record the completion from the `queue-operation` line.** The
  stakeholder's wording. The recordings show that line carries a typed
  prompt in the same shape, so typed text could forge a completion.
- **Corroborate the parent link with the subagent's `.meta.json`.** It
  names the parent's `toolUseId` and a `requestShape`. Ingest reads no
  `.meta.json` today, and an R8 process can write it as easily as a
  transcript. Left for a later record.
- **An unkeyed digest of the root path.** Anyone holding a segment
  could confirm a guessed path (as OQ-58 says for `parinn ingest`).
- **Read a background-end line's `<status>`.** A `completed` one can be interim,
  so its status proves nothing the subagent rule does not.

## Amends ADR-2611301106

[ADR-2611301106][bind] decided that any tool call of another run leaves
a result `unbound` until a structural link orders it. This record adds
those links. REC-29 can now show another run's call apart from a
check's worktree matches by a worktree digest, by hook order, or by
parent links, so such a call no longer leaves the result `unbound` on
its own. A run that no harness session names still keeps the earlier
rule. ADR-2611301106's decision text stays as it is.

## Consequences

- REC-27, REC-28 and REC-29 stay `@pending` until recordings on a supported
  Claude Code release back ASM-23 to ASM-25, what a `SessionEnd` hook's empty
  answer reaches among them.
  Unrecorded now: a background `Bash` call's background-end line, a continued
  subagent, and whether a call run in the background outlives its harness
  session's end.
- A harness session that never ends in the record, and any run with no start
  observation, keep every check in its worktree `unbound`. The agent ends or
  resumes and exits its other harness sessions, then runs the check again.
- A harness session started in another worktree can still write into the check's
  worktree by path. Its worktree digest says where it started, not what its tool
  calls touched. A change it leaves behind shows in the worktree match after the
  call; a change it makes and undoes during the check does not.
- A tool the harness keeps running after its tool result without
  `run_in_background` (Claude Code's `Monitor`) is not recorded as running.
  REC-27 treats it as ended at its result, as before.
- `make` reads worktree matches from the device seat's log alone, while live
  ingest appends held observations to the main run's run seat. The code must
  read both before REC-27's scenario can pass.
- Installing the `SessionEnd` hook in this repository's harness settings is a
  path the stakeholder owns, and asks for consent when it lands.

## Approval

The stakeholder, `jeduden`, is the named security reviewer ENG-29 asks
for, as ADR-2611152235 records. The approval of this record is the
stakeholder's comment on the pull request that lands it, which the
review holds the change to. It binds to the change in that pull
request, not to a later one, and can be checked apart from this record.

The stakeholder approved this record as security reviewer on
3 December 2026. The consent is a [comment on #227][approval], the
pull request that lands it.

Approval: [given][approval].

[approval]: https://github.com/jeduden/parleyinn/pull/227
