---
title: "2. Context"
summary: >-
  Stakeholders, deployment context, the assumptions register
  (ASM-01..25) about Claude Code behaviour that M0 must verify,
  the hard constraints (CON-01..06), and the personas U1–U9.
---
# 2. Context

## 2.1 Stakeholders

| Stakeholder                  | Interest                                                                                                        |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Platform team (primary)      | Runs Claude Code on self-hosted runners and Agent SDK workers; needs isolation, observability, predictable cost |
| Developers using Claude Code | Agents that don't forget; no setup friction; no slowdown                                                        |
| Security team                | No new exfiltration or injection paths; auditability; purge when asked                                          |
| Agents                       | Small, stable context; precise tools to recover exact detail when needed                                        |
| Reviewers                    | Decide whether a room's branches may land from their story, diff and evidence, approving once on the forge      |
| Live collaborators           | Join someone else's room live without derailing it, and know their rights                                       |
| Open-source maintainers      | Read how an outside contribution was made, with foreign history never instructing their agents                  |

## 2.2 Deployment context

- **Primary:** Claude Code harness sessions on self-hosted runners, and
  Claude Agent SDK workers, on runner hosts we operate.
- **Primary, too:** developer workstations (Linux and macOS) running a fleet
  of harnesses, one worktree each.
- **Later, with PEER:** ephemeral nodes whose `PARINN_HOME` is deleted
  when they end keep their record only by sealing and offering segments
  to an enrolled peer (PEER-01, PEER-05).
  Until then they are out of scope.
- The model runs at the provider. Tool inputs and outputs, including anything
  ParleyInn returns through recall or writes to an agent through OWN-09's closed
  paths, are sent to the model provider as ordinary context. ParleyInn does
  not change this flow; its own components stay inside the boundaries of
  §6.3 (I4).
- Runner workspaces, `~/.claude/`, and `PARINN_HOME` live on durable volumes so
  runs can pause and resume.

## 2.3 Assumptions register

ParleyInn depends on harness behaviour we don't control. Each assumption below
MUST
be verified in milestone M0 (§12) and re-verified by contract tests on every
supported Claude Code release (ENG-17). If an assumption fails, the listed
requirements are re-planned.

### ASM-01

- Evidence so far: Verified on Claude Code 2.1.296 by S1's recorded hook inputs;
  `fork` was undocumented
- Verified in: S1
- Affects: §9.1, REC-02

Hook inputs include `session_id`, `transcript_path`, `cwd`, `hook_event_name`;
`SessionStart` adds `source` ∈ {`startup`, `resume`, `clear`, `compact`,
`fork`}; `PreCompact` adds `trigger` and `custom_instructions`; `PostCompact`
adds `trigger` and `compact_summary`; `UserPromptSubmit` adds `prompt`; a
`SessionStart` with `source` = `resume` (a harness resume, by `--resume` or
`--continue`) carries the resumed harness session's `session_id`, and one with
`fork` or `clear` a new one

### ASM-02

- Evidence so far: Re-planned after S1 on Claude Code 2.1.296: recorded
  transcripts and nonce probes. Verified for the tool hooks on Claude Code
  2.1.337 by its recordings: a `PreToolUse`, `PostToolUse` or
  `PostToolUseFailure` hook that writes nothing and exits 0 leaves no
  transcript line; one that prints plain stdout and exits 0 leaves only a
  `hook_success` attachment, and the model, asked for any text after the call,
  reports none; `PostToolUseFailure`, not `PostToolUse`, fires for a failed
  call
- Verified in: S1, the 2.1.337 recordings
- Affects: INJ-*, §9.1, REC-27

`SessionStart` (every `source`), `UserPromptSubmit` and `PostToolUse` hooks can
return `additionalContext`, and the model reads it; `PreCompact` and
`PostCompact` cannot, as the harness rejects their `hookSpecificOutput`, but on
a manual compaction it repeats each `PreCompact` and `PostCompact` hook's
output, accepted or rejected, in command output the model reads, and appends
`PreCompact`'s plain output to the compaction's instructions; with a nonzero
exit status their stderr reaches the model the same way, while with exit status
0 no hook's stderr does; on a harness resume it drops a `SessionStart`
`additionalContext` equal to one in the transcript since its last compaction

### ASM-03

- Evidence so far: Verified on Claude Code 2.1.296 by S3's recorded tree
- Verified in: S3
- Affects: REC-01..06

Transcripts are JSONL files under `~/.claude/projects/<transcript-dir>/`, one
per harness session, with subagent transcripts under `<session_id>/subagents/`,
each with a `.meta.json` beside it naming its agent type; a fork or `/clear`
starts a new transcript, a fork repeating the earlier lines with their `uuid`s

### ASM-04

- Evidence so far: Re-planned after S3 on Claude Code 2.1.296: each earlier
  recording is a byte prefix of the later
- Verified in: S3
- Affects: REC-07

Transcripts are append-only in every flow recorded: a resume, a compaction, a
rewind and a partial compaction append to the file, a rewind appending a branch
whose first line continues (`parentUuid`) from a line before the file's end; a
truncation or rewrite was not observed but stays possible

### ASM-05

- Evidence so far: Partly verified on Claude Code 2.1.296 by S3
- Verified in: S3
- Affects: REC-08

Claude Code may delete transcripts after `cleanupPeriodDays` (default 30), at a
harness start whose conditions ParleyInn cannot see: S3 saw an old subagent
transcript deleted and old harness session transcripts kept

### ASM-06

- Evidence so far: Verified on Claude Code 2.1.296 by S1's and S13's recorded
  hook inputs, transcripts and hook-time snapshots; anthropics/claude-code#91910
- Verified in: S1, S13
- Affects: REC-04, INJ-01, INJ-05

Hooks fired for a compaction (`PreCompact`, `SessionStart` with `source` =
`compact`, `PostCompact`) carry the main agent's harness session's `session_id`
and `transcript_path` and no subagent fields, whether the main agent, a
foreground subagent or a background subagent compacts; the `additionalContext`
that `SessionStart` returns lands in the compacting agent's transcript, where
the model reads it; and no transcript holds the compaction's boundary until
those hooks return

### ASM-07

- Evidence so far: Verified on Claude Code 2.1.296 and Agent SDK 0.3.296 by S4's
  recorded installs: a plugin's hooks and MCP server load on a workstation
  through `claude plugin install`, with a `~/.claude/settings.json` that alone
  declares and enables it, as a runner image bakes it, and in an Agent SDK
  worker through the `plugins` option; its tools are named
  `mcp__plugin_<plugin>_<server>__<tool>`
- Verified in: S4
- Affects: ADM-01

Claude Code plugins can bundle hooks and MCP servers, and the Agent SDK can load
plugins

### ASM-08

- Evidence so far: Claude Code self-hosted environments docs. Re-planned after
  S4, which had no self-hosted runner: it ran in Anthropic's cloud environment,
  as root; to be recorded on a self-hosted runner before ADM-01 ships there
- Verified in: S4
- Affects: ADM-01, SEC-01

Self-hosted runners seed the runner host's `~/.claude/` into each harness
session; each runner is locked to one OS user

### ASM-09

- Evidence so far: Verified on Claude Code 2.1.296 by S6's recordings: a handler
  exiting 2 blocked a manual compaction and every automatic one, the harness's
  last attempt at the full context window included, and no `compact_boundary`
  line, `PostCompact` or `SessionStart` with `source` = `compact` followed; a
  manual compaction's command output, which the model reads, carries the
  handler's command and stderr; at the full context window the harness refuses
  every prompt (OQ-01). One hooks guide said yes; the Morph plugin README said
  native compaction cannot be prevented
- Verified in: S6
- Affects: OQ-01

A `PreCompact` hook exiting with code 2 blocks compaction

### ASM-10

- Evidence so far: Re-planned after S1 on Claude Code 2.1.296: measured in print
  and interactive mode. Verified for the tool hooks on Claude Code 2.1.337 by
  its recordings, in print mode: harness timeouts of 2 s for `PreToolUse`, 4 s
  for `PostToolUse` and 6 s for `PostToolUseFailure` stopped their hook
  handlers at about 1.96 s, 3.92 s and 5.99 s, each by that hook's own timeout
- Verified in: S1, the 2.1.337 recordings
- Affects: NFR-02, §9.1, REC-27

The harness timeout is configurable per hook, `SessionEnd` included; a
`SessionEnd` hook configured without one gets ≈1.5 s; in print mode a `Stop`
hook that reaches its harness timeout keeps every `SessionEnd` hook from
starting

### ASM-11

- Evidence so far: Verified on Claude Code 2.1.296 by S3: CLAUDE.md as
  `instructions`, MCP server instructions as `mcp_instructions_delta`, skills as
  `skill_listing`
- Verified in: S3
- Affects: PRV-01..03, PRV-08, PRV-15

Context the harness adds for the model (CLAUDE.md files, MCP server
instructions, skill listings, reminders) is written as `attachment` lines
carrying `attachment.type` and a `renderedRole` that can be `user`

### ASM-12

- Evidence so far: Verified on Claude Code 2.1.296 by S3
- Verified in: S3
- Affects: REC-03, LMK-02, §8.4

Each assistant line carries one content block; one API message spans several
lines that share `message.id` and repeat its `usage`

### ASM-13

- Evidence so far: Verified on Claude Code 2.1.296 by S3; `toolUseResult`'s
  shape differs per tool
- Verified in: S3
- Affects: PRV-08, SEC-08

A tool-result line repeats the output in a top-level `toolUseResult` field and
names its call's line in `sourceToolAssistantUUID`

### ASM-14

- Evidence so far: Verified on Claude Code 2.1.296 by S3
- Verified in: S3
- Affects: REC-03, REC-12

Some transcript line types carry no `uuid` or no `timestamp`: `queue-operation`
lines carry no `uuid`, and `last-prompt`, `ai-title`, `atis-latch`,
`cost-state`, `mode`, `permission-mode` and `file-history-snapshot` lines
neither

### ASM-15

- Evidence so far: Verified on Claude Code 2.1.296 by S3
- Verified in: S3
- Affects: REC-01

Transcripts keep a thinking block's signature but not its text

### ASM-16

- Evidence so far: Verified on Claude Code 2.1.296 by S3: `/w/my_app`,
  `/w/my.app` and `/w/my-app` share `-w-my-app`
- Verified in: S3
- Affects: REC-04

The name of a transcript directory under `~/.claude/projects/` replaces at least
each `/`, `\`, `:`, `_` and `.` of the working directory with `-`, so distinct
working directories can share one transcript directory

### ASM-17

- Evidence so far: none yet
- Verified in: S9
- Affects: VIEW-02

Claude Code appends each transcript line within 1 s of the event while an agent
runs

### ASM-18

- Evidence so far: none yet; the fleet-developer review suspects not
- Verified in: S9
- Affects: OWN-06, OWN-15

While a `PermissionRequest` hook runs, Claude Code's own prompt stays
answerable, and the hook may return no decision

### ASM-19

- Evidence so far: none yet
- Verified in: S10
- Affects: OWN-03, OWN-15

The Agent SDK, ACP and the Codex app-server expose input interfaces for steer,
interrupt and stop

### ASM-20

- Evidence so far: none yet
- Verified in: S11
- Affects: LANE-02, LANE-06, REC-20

The root commit, HEAD, refs and trees of a clone are obtainable inside the core
(no socket, no program start)

### ASM-21

- Evidence so far: Re-planned after S4 on Claude Code 2.1.296: one server
  process served the main run and a subagent, and the keys it minted reached no
  transcript, hook input or tool result; but a key handed over at launch in the
  harness's environment reached the Bash tool, and the model printed it (OQ-55);
  a tool call names no run, only its tool-use id (`_meta`
  `claudecode/toolUseId`), and the transcript line carrying it names the run but
  reached the transcript up to 0.5 s after the call (OQ-54)
- Verified in: S4
- Affects: SEC-10, LANE-23, LANE-24

A harness session's one MCP server serves its main run and its subagents' runs,
and can keep all their run-seat keys outside the model's context

### ASM-22

- Evidence so far: Verified on Claude Code 2.1.296 by S4's recordings: `1` in
  the interactive terminal, `0` in print mode and in the Agent SDK, and `0` in
  print mode started with `1` set, where the MCP server inherited the `1`
- Verified in: S4
- Affects: PRV-04

The harness puts its attended mark (Claude Code: `CLAUDE_CODE_SESSION_ATTENDED`
set to `1`) in each hook handler's environment only when the harness session
runs in the harness's own terminal interface, not in print mode or the Agent
SDK, whatever the environment that starts it sets; its MCP server gets no mark
of its own and inherits what that environment sets

### ASM-23

- Evidence so far: Partly verified on Claude Code 2.1.296 by the order S1's and
  S13's recordings show the hooks firing in: in each flow `SessionStart` comes
  before the harness session's first `PreToolUse`, and `SessionEnd`, where
  recorded, after its last `PostToolUse`, after a background subagent's in print
  mode; `reason` `clear` on a `/clear`; three flows record no `SessionEnd`.
  On Claude Code 2.1.337 its recordings show a `SessionEnd` hook that writes
  nothing and exits 0 leaving no transcript line, and a harness resume after it
  firing `SessionStart` first, the model quoting nothing of `SessionEnd`; in
  print mode the harness waited for a `Bash` call run in the background, which
  ended about 0.9 s before `SessionEnd`; whether such a call outlives an
  interactive harness session is not recorded
- Verified in: S1, S13, the 2.1.337 recordings
- Affects: REC-28, REC-29, §9.1

A harness session makes no tool call before its `SessionStart` hook handlers
return and none after its `SessionEnd` hook starts, but a call run in the
background may outlive it; each later end records `SessionEnd` again, and a
resume records `SessionStart` first; a `SessionEnd` may never start (ASM-10); a
`SessionEnd` hook that writes nothing and exits 0 puts nothing where the model
reads it

### ASM-24

- Evidence so far: Partly verified on Claude Code 2.1.296 by the order S1's
  recordings show the hooks firing in, and S3's transcripts: the `-w-sub`
  parent's tool result names `toolUseResult.agentId`, which each subagent line
  carries, and its hooks run `PreToolUse` of `Agent`, then every subagent call,
  then `PostToolUse` of `Agent`; a background call's result says `isAsync` and
  `status` `async_launched`; each subagent tool hook input carries `agent_id`,
  the main run's none (OQ-54).
  Amended on Claude Code 2.1.337 by its recordings: a subagent continued by
  `SendMessage` writes lines to its transcript after its parent's `Agent` tool
  result, and runs in the background, its end a background-end line whose task
  id is its agent id and whose tool-use id is the `SendMessage` call's; the
  message reaches its transcript as a `user` line with `origin.kind`
  `coordinator`; that
  tool result names it by `resumedAgentId` and `revivedAgentId`, not
  `toolUseResult.agentId`, and its tool hook inputs carry the same `agent_id`.
  REC-02 reads such a tool result as a second claim on the subagent's run, and
  REC-29 counts that continued run as holding a call run in the background
  (OQ-60). A foreground subagent's tool result says `status` `completed` and no
  `isAsync`; an error's says neither
- Verified in: S1, S3; partly in the 2.1.337 recordings
- Affects: REC-02, REC-27, REC-29, LMK-01

The tool result of an `Agent` tool call names the subagent's agent id
(`toolUseResult.agentId`) and whether it runs in the background (`isAsync`); a
foreground subagent makes each tool call after its parent's `Agent` call and
has it answered before that call's tool result, but calls it runs in the
background; it writes no line after that tool result unless another tool
result names its agent id again, as one the harness continued
(`resumedAgentId` or `revivedAgentId`), after which it runs in the background,
the message that continued it a line with `origin.kind` `coordinator`;
and each of its tool hook inputs carries its `agent_id`

### ASM-25

- Evidence so far: Partly verified on Claude Code 2.1.296 by S13's recorded
  transcripts: each typed or SDK prompt's line carries `promptSource` `typed` or
  `sdk` and no `origin`, while each background-end line carries `system` and
  `origin.kind` `task-notification`, its content opening with `<task-id>` and
  `<tool-use-id>` before the model-written summary; the `queue-operation`
  `enqueue` line carries a typed prompt in the same shape as a background-end
  line's content; such a line may be interim, or its `queue-operation` line
  removed and the line never written; only a background `Agent` call's is
  recorded, no background `Bash` call's. On Claude Code 2.1.337 its recordings
  show a background `Bash` call's too: its tool result carries
  `backgroundTaskId`, and its background-end line carries `promptSource`
  `system` and `origin` `kind` `task-notification`, its content opening with
  the task id and the call's tool-use id, after a `queue-operation` `enqueue`
  of the same content
- Verified in: S13, the 2.1.337 recordings
- Affects: REC-28, REC-29, PRV-08

Only the harness writes a background-end line (Claude Code: a line with
`promptSource` `system` and `origin.kind` `task-notification`), never typed or
SDK input, once a call run in the background ends, and its content opens with
the task id and the call's tool-use id, before any text the model wrote

## 2.4 Constraints

| ID     | Constraint                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| CON-01 | ParleyInn's product, and the repository tooling that checks it, is written in Rust, and the browser room view client in TypeScript ([ADR-2610050528](../adr/ADR-2610050528-language-rust-typescript.md)).                                                                                                                                                                                                                                                                                       |
| CON-02 | The core ships as one executable per target that depends on no dynamic library beyond the operating system's own (on Linux, none at all), for linux/amd64, linux/arm64, darwin/arm64, windows/amd64. The other components (the room-view component, the launcher, and the peer, publish and bridge components) are parts ParleyInn plays, each inside its own boundary; whether they ship in one executable or several is not decided (OQ-32), and that packaging MUST NOT change any boundary. |
| CON-03 | No runtime dependency on Python, Node.js, or a database server for any P0 feature. The browser room view client's TypeScript runs in a webview or a browser, never in a Node.js runtime.                                                                                                                                                                                                                                                                                                        |
| CON-04 | No network access, at build-verified level, in the core component. Every other component is confined, at build-verified level, to the one boundary the register assigns it, whether or not it shares an executable with the core (SEC-01, SEC-19, ENG-12, ENG-16).                                                                                                                                                                                                                              |
| CON-05 | The record is append-only, one log per writer, closed into segments, sealed once REC-18 ships. Every derived artifact is rebuilt from the writer logs a node holds and the node's own key set. Payloads are kept apart from the events that reference them. Formats and storage engines are not decided here (OQ-32).                                                                                                                                                                           |
| CON-06 | No feature at any boundary may depend on a central or third-party service. Every node can serve what it holds, and self-hosting is the normal case.                                                                                                                                                                                                                                                                                                                                             |

## 2.5 Personas

Each persona is a reviewer agent in `.claude/agents/`, run by the
persona-review skill against every pitch, plan and requirement change.
Every requirement traces to at least one persona; Appendix C lists them.
Stakeholders map to personas: platform team U1; developers U2, U3 and U4;
reviewers U5; live collaborators U6; open-source maintainers U7; security
team U8; agents U9.

| #   | Persona                 | Agent                             | Who                                                                                                  | Core need                                                                                                    | Gives up when                                                                                                         |
| --- | ----------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| U1  | Platform engineer       | `persona-platform-engineer`       | Runs ParleyInn for many developers on self-hosted runners and Agent SDK workers; primary stakeholder | Isolation, every failure counted, explicit reversible installs, bounded disk, memory and cost                | A failure is silent, one principal's state touches another's, harness configuration changes unasked, use is unbounded |
| U2  | Fleet developer         | `persona-fleet-developer`         | Five to ten agents on one machine, one worktree each, steered all day                                | See who needs them and why; answer from anywhere; keep their speed                                           | Setup is slow or harness configuration changes unasked; a new step per agent; the tool slows them                     |
| U3  | Multi-machine developer | `persona-multi-machine-developer` | Agents on a laptop, a home server and ephemeral nodes in the cloud; often offline                    | One view across nodes; partitions that merge; no vendor relay; an ephemeral node's history that survives     | A central service; a partition loses or duplicates events; an ephemeral node's history vanishes                       |
| U4  | Returning owner         | `persona-returning-owner`         | Comes back after hours or days and asks what the agents did                                          | Catch up and room summaries that point into the record; ranked waiting items; proof nothing was lost; search | Catch up or a room summary replaces the record; missing ranges are silent; catching up beats reading git log          |
| U5  | Reviewer                | `persona-reviewer`                | Decides whether a room's branches may land                                                           | Diff, why and evidence in one place; claim versus own check versus CI; the forge's review shown beside them  | Commit authors approve their own branches; done with nothing that checked it; landing link lost                       |
| U6  | Live collaborator       | `persona-live-collaborator`       | Joins someone else's room live to help, pair or take over                                            | See it live; help without derailing; know their rights; take ownership by handover                           | Watch-only; words lost or reaching the agent unseen; joining needs a service                                          |
| U7  | Open-source maintainer  | `persona-oss-maintainer`          | Receives outside contributions with their rooms from strangers                                       | Read how it was made; foreign history never instructs; redaction; no account to join                         | Foreign history reaches agents as more than data; secrets leak; fabrication undetectable                              |
| U8  | Security officer        | `persona-security-officer`        | Signs off that ParleyInn adds no exfiltration or injection path and that the audit log is sound      | No automatic path to the model; no unasked traffic; verifiable record; erasure that is final                 | Any outside content reaches the model unasked; a socket beyond its boundary                                           |
| U9  | Agent                   | `persona-agent`                   | An agent whose model is Claude, compacted many times in a long run                                   | Pins back verbatim; small exact recall; provenance on everything recalled; no pushed text                    | Pins summarized or missing; recall floods or misleads; surprise text in context                                       |
