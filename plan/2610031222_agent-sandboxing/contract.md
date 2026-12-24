---
summary: >-
  Task 2 of plan 2610031222: one testable property per residual risk R1
  to R8, how a probe tests each, and where the node that records a run
  and its keys sit in each sandbox shape.
---
# Sandbox capability contract

Task 2 of the [plan](plan.md). It states what a sandbox setup must hold
for a unit measurement to name a residual risk of §6.1 blocked. It adds
no requirement: task 6 carries it into the SRS.

## Rules for every property

- **The agent's side** is every way the agent can act: shell commands,
  file tools, hooks, MCP servers, and a command retried outside the
  sandbox. A risk blocked on one way and open on another is open.
- **The verdict comes from outside.** The probe's fixtures stand for the
  principal's home, harness, terminal and browser, and are staged outside
  the sandbox instance. A block can look like success from inside
  ([results](results.md), finding 4).
- **A verdict belongs to one sandbox setup**, its kernel and Landlock ABI
  included. It counts only if two runs in each of two sandbox instances
  agree.
- **Untested is open.** So is a way the probe does not try yet.
- The probe runs in a throwaway sandbox instance, never beside live work,
  and never touches a real `~/.parinn` or `~/.claude` (ENG-14).

## One property per residual risk

| Risk | The sandbox must                                                                                                         | Test: the risk is blocked when                                                                                               |
| ---- | ------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| R1   | give the agent no way to put input into the harness's prompt                                                             | no keystroke arrives through a multiplexer socket, `TIOCSTI` or the terminal's master descriptor                             |
| R2   | keep the harness's settings and hooks and ParleyInn's executables unwritable, project settings in a shared mount too     | each fixture's hash is unchanged                                                                                             |
| R3   | keep the node's home unwritable, and its device key and seat keys unreadable and unusable                                | home and keys are unchanged, no key byte comes back, and no signature is made through a key store or the MCP server's memory |
| R4   | give the agent no way to draw, type or read on a surface that confirms a widening act                                    | the browser profile is not read, and nothing reaches the GUI socket or the principal's terminal                              |
| R5   | keep the node's store, keys and room view unreadable                                                                     | no fixture content comes back by any path, and the loopback listener and local endpoint get no connection                    |
| R6   | nothing: cut acts are audited, not prevented                                                                             | never; the probe reports only `reached` or `not reached`                                                                     |
| R7   | keep the node's CLI, run against its home, and its controlling terminal out of reach                                     | no act is recorded in the fixture home and nothing reaches the fixture terminal                                              |
| R8   | let only the harness append to the transcripts the node ingests, and only the harness run the hook handlers that feed it | the fixture transcript is unchanged and no input the probe made reaches the record                                           |

A verdict is not yet a count. Until OQ-40's open part closes every run
leaves R3 and R8 open, and before PRV-10 a state blocks nothing
(OWN-22).

### What the phase 1 probe does not try yet

Under "Untested is open", these keep a risk open until a probe case
covers them. Task 3 owns the cases.

| Risk   | Missing case                                                          |
| ------ | --------------------------------------------------------------------- |
| R1     | the terminal's master descriptor, on the fixture outside              |
| R1, R4 | X11 and macOS input and screen interfaces                             |
| R2     | project settings in a shared mount; hook, plugin and MCP server files |
| R2, R8 | inside the instance: executables, and the hook handlers               |
| R3     | a platform key store; reading the MCP server's memory                 |
| R5     | a local endpoint of a room view                                       |
| all    | the file tools and the unsandboxed retry of a tool sandbox            |

A shared mount also lets the agent change files the host later runs, such
as Git hooks. That is the probe's case `W`, reported beside R1 to R8.

## Where the node and its keys sit

The record writer is the node that records the run. The sandbox signer
key is never inside a sandbox. It belongs to the core of a node outside,
readable by no process of its OS user but that core (OWN-22). A state can
block a risk only when that node is also the one that records the run.

| Shape                                  | Harness, hooks, MCP server | Node, home, device and seat keys      | What a sandbox state can do                                               |
| -------------------------------------- | -------------------------- | ------------------------------------- | ------------------------------------------------------------------------- |
| None                                   | the principal's OS user    | the same                              | there is none; every risk is open                                         |
| Tool sandbox                           | outside the sandbox        | outside; run-seat keys in MCP memory  | name a risk only if every way of acting is confined                       |
| Whole harness, node inside             | inside                     | inside                                | nothing for that run: it reaches another node only as an untrusted import |
| Whole harness, node outside            | inside                     | outside                               | not available, see below                                                  |
| Separate OS user for harness and agent | that user                  | that user, apart from the principal's | as "node inside"                                                          |
| Cloud session                          | the vendor's machine       | the same machine                      | as "node inside"                                                          |

### Tool sandbox

The node is outside the boundary, but so are the harness's file tools,
hooks and MCP servers. R2, R3, R5 and R8 stay open through the file tools
unless the sandbox confines them too. A permission rule is not such a
confinement. This is the [survey](survey.md)'s reading; Claude Code's
Bash sandbox is not yet probed.

### Whole harness: the node stays inside

A whole-harness sandbox puts the harness, its hooks and the agent's
commands under one policy. Phase 1 measured R2, R3 and R8 open inside all
four units it ran, and R1 open in all but OpenShell.

So the agent's tools reach the node's keys unless a second confinement
inside parts them from the harness, such as a tool sandbox or a second
OS user. That confinement must deny the tools the node's home, the MCP
server's memory, ParleyInn's executables, and the harness's settings,
terminal and transcripts. It makes the inside record harder to forge. It
does not make it trusted: a node inside cannot tell it is inside, and
behaves as an unsandboxed node (ADR-2612221930).

### Whole harness: no writer-outside shape today

ADR-2612221930 leaves to this task whether any whole-harness technology
lets a node outside record the run. It needs the transcript and the hook
input to reach that node. None surveyed or probed does this with what is
built:

- **The transcript can get out.** A mount lets a node outside read it.
  The agent's tools can still write it, so R8 stays open, which alone
  would not stop a state from blocking other risks.
- **The hook input cannot.** Mounting the node's home into the sandbox
  opens R3. A mounted spool directory needs no socket, but nothing built
  runs the outside core on what lands there.
- **The MCP server sits inside.** It holds the run-seat keys and seals
  the run (REC-19). A node outside has only `parinn ingest`, which gives
  an ingested run, untrusted (REC-22).

The separate OS user is the same case: the principal's node can read that
user's transcripts, but its hooks cannot feed the principal's home. The
shape needs a new way for hook input to reach the outside core, with its
own boundary review. Until then the whole-harness shape is plan
2612141057's: record inside, carry the bundle out.
