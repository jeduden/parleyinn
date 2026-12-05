---
id: ADR-2612050835
title: "A subagent run a tool result continues orders nothing under REC-29"
status: accepted
summary: >-
  Claude Code 2.1.337's recordings show a subagent continued by
  `SendMessage`: it writes lines after its parent's `Agent` tool
  result, runs in the background, and is named by `resumedAgentId` and
  `revivedAgentId`, not `toolUseResult.agentId`. REC-02 reads such a
  tool result as a second claim on the subagent's run, so its parent
  link names no tool call, and REC-29 counts that run as holding a call
  run in the background, so no result in it or below it binds as clean.
  It fails closed, as the stakeholder's ruling of 30 November asks; it closes OQ-60. No
  requirement ENG-29 guards changes.
---
# ADR-2612050835: a continued subagent orders nothing

Accepted on 5 December 2026. It applies the stakeholder's ruling of 30
November 2026 to OQ-60. An ordering the record cannot prove is unclean.
No timestamp may order anything.

## Context

[ADR-2612031005][links] lets REC-29 order a subagent run's tool calls
by its parent link: the subagent's run is answered by its `Agent`
call's tool result, or, for one run in the background, by its
completion event. It rests on ASM-24: a subagent writes no line after
that tool result unless another tool result names its agent id again.
That record's own risk table expected a second tool result to leave no
link; the code did not yet read one.

The Claude Code 2.1.337 recordings (`testdata/claude-code/2.1.337`,
flow `subagent-continue`) record that second tool result. A foreground
`Agent` call runs `echo one` and is answered. A `SendMessage` call to
the subagent's agent id then continues it:

- its tool result names the subagent by `resumedAgentId` and
  `revivedAgentId`, never `toolUseResult.agentId`, and says nothing of
  the background;
- the subagent writes `echo two` and more to the same `agent-<id>.jsonl`
  after its parent's `Agent` tool result, its hook inputs carrying the
  same `agent_id`;
- it runs in the background: its end is a background-end line whose task
  id is its agent id and whose tool-use id is the `SendMessage` call's.

Read as before, the subagent's parent link named the `Agent` call. A
call of its parent made after that call's tool result, the
`SendMessage` call among them, counted as ordered after every call of
the subagent, `echo two` included, which ran after it.

## Decision

- **A second claim (REC-02).** A tool result, any tool's, whose
  `toolUseResult` names an agent id by `resumedAgentId` or
  `revivedAgentId` claims that agent id again, kept as a structural
  field like the `Agent` tool result's agent id. It counts from any line
  of tool results and in any harness session, so it never depends on
  which tool or line carried it. The subagent's run is then continued,
  and its parent link names no tool call, whatever other tool result
  names it. A lone continuation never becomes a parent link of its own:
  it names no call the subagent's lines lie inside.
- **A background call (REC-29).** A continued subagent's run counts as
  holding a call run in the background, so under (c) no run whose
  lineage passes through it is ordered, and no result of a check in it,
  or in a run reached through it, binds as clean. Its completion event
  orders nothing: it can be interim, and the `SendMessage` call it names
  is not the call the subagent's earlier lines lie inside.
- **Names.** The domain model's subagent gains "continued", which is
  not a harness resume: a continued subagent keeps its run.
- OQ-60 is closed by this record. ASM-24's statement names the
  continuing tool result's fields, and its evidence records the
  2.1.337 flow.

## Alternatives

- **Order the continued calls by the `SendMessage` call.** Its tool
  result comes before the subagent's later calls, and its completion
  event after them, so the continued calls lie inside it. But the
  completion event can be interim (ASM-25), and nothing structural
  says the subagent wrote no line between the `Agent` call's tool
  result and the `SendMessage` call. The stakeholder ruled that an
  ordering the record cannot prove is unclean.
- **Order by transcript timestamps.** Ruled out by
  [ADR-2611301106][bind] and again here.
- **Read only `SendMessage`'s tool results.** Another tool, or a later
  harness, may continue a subagent under the same fields; reading any
  tool's fails closed.

## Amends ADR-2612031005

[ADR-2612031005][links] decided that a parent link two tool results or
two runs claim names no call. This record adds the continuing tool
result to the claims and makes a continued subagent's run count as
holding a call run in the background. Its other facts, the hook order
and every PRV-08 sentence stay as they are; its decision text stays as
it is.

## Consequences

- A planned check run while a subagent of its harness session has been
  continued stays `unbound`, as does every check in such a subagent.
  The agent runs the check again in a harness session with no
  continued subagent.
- A forged `resumedAgentId` can only leave a result `unbound`; it can
  raise none (R8).
- REC-02 and REC-29 stay `@pending`: their scenarios name the
  continued subagent, and a unit test replays the `subagent-continue`
  and `subagent-default` flows.
- On 2.1.337 an `api-request-blob` line copies the request's messages,
  `tool_use` blocks included. Ingest currently reads each such block as
  a call that names no tool call and runs on, which leaves every result
  of that harness session `unbound` on its own. No requirement asks for
  that reading; it is a separate finding, not decided here.

[links]: ADR-2612031005-structural-links-for-a-clean-result.md
[bind]: ADR-2611301106-bind-across-runs-by-structure-only.md
