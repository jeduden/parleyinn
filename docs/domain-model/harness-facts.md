---
title: "Harness facts"
order: "02"
summary: >-
  The harness's own facts that ParleyInn records and names: the harness, harness sessions and transcripts, hooks, turns and compaction.
---
# Harness facts

ParleyInn records and names the harness's own facts. It does not manage them.
It changes only harness configuration, under I7.

- **Harness**: The external program that runs agents, such as Claude Code or the
  Agent SDK. It keeps their transcripts, compacts their context and calls
  ParleyInn through hooks where ParleyInn writes to an agent, and, writing
  nothing, where it records a planned check's worktree matches or a harness
  session's end; ParleyInn reads the rest of a run from its transcripts.
- **Harness session**: The harness's own unit, which yields one transcript, plus
  one per subagent where the harness writes them apart (ASM-03). Named only when
  describing the harness, never as a ParleyInn unit. One whose harness process
  descends from a run's tool call records no `user` event (PRV-15); recall taint
  passes between its runs and that run (SEC-13). Such a harness session is
  **nested**. Its **process ancestry** is the chain of processes a hook handler
  of it descends from, read inside the core: a harness process above the harness
  session's own makes it nested. Its **start observation** is each of its
  `SessionStart` hook observations, keeping the worktree digest of the worktree
  its `cwd` resolves to, and its **end observation** each structural hook
  observation its `SessionEnd` hook records, keeping nothing of the input but
  the harness session (REC-28). The session binding its hook handler keeps in
  the home (REC-13) is no start observation and lies outside the record.
- **Transcript**: The harness's file of what a harness session did. A
  **transcript source** is a transcript ParleyInn ingests (Ingest marker,
  `parinn ingest`); a shrunk transcript or a rewritten prefix starts a new
  **transcript generation** (REC-07). The **transcript roots**
  (`transcript.roots`) are the directories ingest reads transcripts from by
  default (REC-01, SEC-18). An **allowed root** is a directory within which
  every path ParleyInn receives from a hook input, transcript or settings layer
  must resolve: the transcript roots, the home, and, for reading only, a run's
  worktree and its repository's git directory (SEC-18). The one received path
  ParleyInn may read outside every allowed root is a regular transcript file the
  principal names on `parinn ingest --path` at a terminal, as a widening
  principal act (REC-22, SEC-18); a path from a hook input or transcript line
  never takes that exception. Git's own fixed configuration files are no
  received path: REC-27's read may open them read-only at their fixed places
  (SEC-18). Apart from those files, every path outside every allowed root is
  refused. As a
  ParleyInn term, "source" is a transcript source or a trusted source; the
  harness's `source` field and §6.1's threat sources keep their own sense. Each
  **transcript line** is one JSON value, recorded as one event. Its event keeps
  the line's well-formed `timestamp` as its **transcript timestamp**, a field
  outside the chained header that is no structural field and never trusted;
  `seq` alone orders events (REC-12), and time marks alone age them (REC-15). A
  harness version's **recorded shape** is, per line
  type (an attachment by its type, a `system` line by its subtype), the keys its
  recorded lines all carry and those any carries, generated from that version's
  recorded transcripts (ENG-17), and per hook the same of its recorded hook
  inputs. A transcript line or hook input whose shape differs from the one
  recorded for its harness version is **format drift**, counted and audited
  (REC-26): such a line of a type no supported version records is stored
  `unparsed` (REC-05), any other is kept whole, redacted, as untrusted
  `harness_text`, and such a hook input gets the empty answer. A **bookkeeping
  line** is a transcript line that matches exactly, every key it needs and none
  beyond, the recorded shape of a line type the harness writes of its own
  requests to the model and its harness session's state, holding no tool call
  and no tool result whatever copy of one it holds
  (Claude Code: `atis-latch`, `cost-state` and `mode`,
  and from 2.1.337 `api-request`, `api-request-blob`, `api-request-route`,
  `api-request-shape`, `data-flow-records` and `tools-used`). An
  `api-request-blob` line copies a request's messages, the run's tool calls
  and tool results among them. A bookkeeping line is recorded like any other
  line, as `harness_meta` (`atis-latch`, `cost-state`, `mode`) or
  `harness_text` (the rest), and is untrusted (PRV-02), and counts as holding
  no tool call and no tool result, whatever copy of one it holds (REC-29). Its
  `harness_meta` ones are among the metadata lines, beside model tokens, that
  `harness_meta` holds (Record). Any other line of such a type is format drift
  like any other line (REC-26), and counts each tool call it seems to hold as
  one that names none and runs on (REC-29).
- **Hook**: The harness's callback into ParleyInn, carrying its **hook input**,
  a JSON object (§9.1). The core's hook handlers answer it. ParleyInn installs
  the hooks through which it writes to an agent: `SessionStart`,
  `UserPromptSubmit` and `PermissionRequest`; beside them, matched to `Bash` and
  once the recordings REC-27 names allow, hooks that write nothing to it:
  `PreToolUse`, `PostToolUse` and `PostToolUseFailure`, which record a planned
  check's worktree matches, `unknown` for one in the background or whose planned
  check cannot be decided, and nothing for any other call, and write no output
  and nothing on stderr, so nothing to the agent (REC-27); and, writing nothing
  too and once REC-28's recordings allow, `SessionEnd`, which records a harness
  session's end observation (REC-28). A hook observation's **hook order** is its
  place among those this node's hook handlers recorded, taken while its hook
  runs: start observations, end observations and worktree matches keep it, and
  it alone orders them across harness sessions, as their place in a writer
  follows ingest, not the hook (REC-28, REC-29). Git's hooks are always
  qualified, as the commit hook.
- **Attended mark**: The harness's mark, in each hook handler's environment,
  that a harness session runs in the harness's own terminal interface, not in
  print mode or the Agent SDK (Claude Code: `CLAUDE_CODE_SESSION_ATTENDED` set
  to `1`, ASM-22). The harness sets it whatever started it; the MCP server gets
  none of its own and inherits what started the harness, so only a hook handler
  reads it. A `UserPromptSubmit` hook observation records it as a structural
  field, which can only keep `user` untrusted, never make anything trusted
  (PRV-04). A **prompt match** is the structural event naming the `user` event a
  prompt commitment was used up by, its `prompt_id` and whether it matched
  (PRV-08).
- **Tool-use id**: The harness's id for one tool call, carried by the call's
  transcript line, by its MCP call (Claude Code: `_meta` `claudecode/toolUseId`)
  and by the call's hook inputs (REC-27), whose `agent_id` names a subagent's
  run (ASM-24). The MCP server finds the run that made a call only by the
  transcript line carrying it (PRV-14). A **background-end line** is the
  transcript line the harness writes when a call run in the background ends,
  which only the harness writes (Claude Code: `promptSource` `system` with
  `origin.kind` `task-notification`, ASM-25); only such a line records a
  **completion event**, the structural event naming the tool-use id of the call
  it reports, never a `queue-operation` line, which can carry typed text
  (REC-28). A background-end line naming a subagent is **interim** where the
  subagent, or a run below it that no other run continued since, holds a call
  run in the background or was continued (ASM-25, REC-29), until each such call
  has its completion event and the last turn of each of these runs is over. An
  interim one ends nothing (LMK-01).
- **Turn**: One exchange between the harness and the model, from an input to the
  model reply that ends it. A **turn end** is that reply: one that stops for no
  tool call and no harness pause. A **subagent start** is the tool call that
  starts a subagent or continues it (REC-02, LMK-01). A **subagent end** is a
  subagent's `subagent_result` event (LMK-01) or, for one run in the background,
  the background-end line naming it that is not interim (LMK-01, REC-29). A
  **tool turn** is a turn whose input a run's tool call supplied (PRV-15): the
  message a tool call that continues a subagent sends it, which the harness
  marks (Claude Code: `origin.kind` `coordinator`, ASM-24), a subagent's
  delegated task or a nested harness session's prompt. A span's start says only
  what the record shows of its turn: a user turn, a tool turn only where the
  line carries that mark, and otherwise just a turn (LMK-01). The harness starts
  a subagent by a tool call (Claude Code: `Agent`), and only that call's result,
  or one that continues the subagent, names it (REC-02). A **user turn** is the
  turn that text typed at the harness's own input starts (its prompt, or the
  terminal the launcher hosts): a person's message in `interactive` deployment
  mode, a pipeline's in `automation`. A line the launcher carried in starts no
  user turn: the launcher records the carried text's commitment as its **turn
  trigger** (what started a turn, LANE-14). Only that typed text is `user`,
  trusted only when matched to the prompt commitment of the text a
  `UserPromptSubmit` hook got and its hook handler found the attended mark
  (PRV-04), while no run on the node leaves R3 or R8 open (PRV-08). Other free
  text the harness writes or adds to the model's input is `harness_text`, never
  `user` and never trusted, unless it is a turn's model reply, a tool result, a
  file's or an MCP server's text or a subagent's report (PRV-08, PRV-15,
  PRV-03). A nested harness session's prompt, which a run's tool call supplied,
  is never a user turn.
- **Compaction**: The harness replacing earlier context with a compaction
  summary when the context window fills or when asked. ParleyInn neither
  performs
  nor controls it (NG1), and sends the harness nothing for it; it records it
  from the transcript and restores pins after it (I3). The harness's own call
  that writes the summary is a harness internal, no agent and no run, and
  ParleyInn
  records nothing for it (REC-02). While the `SessionStart` hook after it runs,
  nothing names the compacting run (ASM-06).
