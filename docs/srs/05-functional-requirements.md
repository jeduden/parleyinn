---
title: "5. Functional requirements"
summary: >-
  Normative functional requirements for the record (REC). The other
  families continue in 05a to 05f.
---
# 5. Functional requirements

## 5.1 Record (REC)

### REC-01

- Pri: P0
- Ver: T
- Traces: I1

ParleyInn MUST ingest Claude Code transcripts from the transcript roots
(`transcript.roots`, default `~/.claude/projects/`).

### REC-02

- Pri: P0
- Ver: T
- Traces: I1

A harness resume MUST continue its run only if it keeps its harness session,
else start a new run, and a harness clear or a harness fork MUST start a new
run.
The harness's own call that writes a compaction summary MUST NOT become an agent
or a run.
ParleyInn MUST ingest each subagent as a separate run, tied to its parent's run
by a parent link, recording the harness's agent id when the transcript provides
it, and split a transcript containing several agents by run.
Ingest MUST keep, as structural fields of the tool result of an `Agent` tool
call, the agent id it names and whether the harness ran the call in the
background (ASM-24), so the parent link of the subagent run with that agent id
names that tool call by its tool-use id; the parent link of a subagent run whose
agent id two tool results or two runs of one harness session claim MUST name no
tool call, so it orders nothing under REC-29.
A tool result, any tool's, that names an agent id as a subagent the harness
continued (Claude Code 2.1.337: `resumedAgentId` or `revivedAgentId` of
`SendMessage`'s, ASM-24) MUST count as a second claim on it, in any harness
session, kept as a structural field like the `Agent` tool result's, so that
subagent's run is continued and its parent link names no tool call.
An agent MUST be identified by its node, its harness and the harness's agent id
across harness sessions, and where the harness gives no stable agent id, each
run MUST be its own agent, as MUST each subagent's run, whatever agent id the
harness records; an agent's later runs inherit its rooms for recall (RCL-05),
for restore (PIN-10) and for its directed posts (LANE-12), never a seat, add or
role, and join only under LANE-23.
For restore and directed posts, its rooms MUST be every room its earlier runs
had a seat in, even one their seats all left or lost to a kick or a bar, and for
recall only the rooms where a seat of its runs is still a member (RCL-05; open:
OQ-45).

### REC-03

- Pri: P0
- Ver: T
- Traces: I1, I10

Ingestion MUST be incremental and idempotent: each transcript source has an
ingest position (a byte offset and a hash of the consumed prefix), and
re-ingesting MUST NOT create duplicate events.

### REC-04

- Pri: P0
- Ver: T
- Traces: I1, I10

ParleyInn MUST attribute events to runs from the transcript source, never from
hook input identity alone.
A line a harness fork repeats, carrying the `uuid` of a line in another
transcript of the same transcript directory, MUST be recorded once, in the
writer of the run it belongs to: the run of the one harness session that no
`SessionStart` hook observation with `source` = `fork` names, the same whichever
transcript is ingested first unless a hold below releases it; with no such
observation, the run whose writer first recorded the line on this node, recorded
as a structural event and audited.
Every other run whose transcript repeats it MUST record a repeat reference to
that event's address, never a copy, and only when the line's canonical content
equals that event's and both have the same origin and recorder; a `uuid` match
with other content MUST be recorded as its own event, counted and audited as a
conflict, and a witnessed line MUST NOT become a repeat reference to an ingested
event but MUST be recorded as its own event in its own run's writer, audited.
A repeated line counts as read from its owning run's transcript source.
A repeated line read before its owning run's MUST be held at an ingest marker,
up to 30 s†, until that run's transcript is ingested, but a witnessed line MUST
NOT be held for a transcript no MCP server of this node holds a session binding
for; every hold MUST be counted and shown by `parinn status`, and released into
its own run's writer, audited, after 30 s† or once that transcript is gone
(REC-08).
A repeated line whose `uuid` names a purged event MUST be refused, never
recorded again, and counted and audited; the record MUST keep that `uuid` beside
the tombstone, with the line's byte offset and length in its transcript source
(ADM-07), never anything else derived from the line's content.

### REC-05

- Pri: P0
- Ver: T
- Traces: I1, I6

Lines ParleyInn cannot parse, or whose type it does not recognize, MUST be
stored as `unparsed` events containing the redacted raw line, never dropped, and
increment a counter.

### REC-06

- Pri: P0
- Ver: T
- Traces: I1, I10

Every event MUST carry an address (writer, `seq`), where `seq` is strictly
increasing, gap-free and never reused within that writer's log, and assigned
only by that writer inside its append transaction.
No node-local ordering MAY be accepted or shown as an address.

### REC-07

- Pri: P0
- Ver: T
- Traces: I1, I6

If a transcript source shrinks or its consumed prefix, with each byte span a
purge erased or ingest refused zeroed (SEC-31), no longer matches the stored
hash, ParleyInn MUST start a new transcript generation, retain every previously
ingested event, and write an audit entry.
It MUST ingest the new generation past the longest prefix equal, by content, to
the earlier generation's ingested lines, ending before a purged or refused line,
of which nothing is kept to compare, and refuse a line a purge erased by the
harness's own `uuid`, kept beside the tombstone (REC-04, SEC-31), keeping each
refused line's byte offset and length and zeroing its byte span in its own
source's hash the same way.
A purged line whose `uuid` is absent or changed by redaction (SEC-08) cannot be
refused (OQ-57): a new transcript generation of its source MUST wait for
`parinn ingest`, audited and counted, and ParleyInn MUST count and audit, as
unchecked against purged lines, each line it records that keeps no `uuid` and
has that purged line's byte length, in the same transcript directory.

### REC-08

- Pri: P0
- Ver: T
- Traces: I1, I6

The record MUST NOT depend on transcript files after ingestion. `parinn verify`
MUST report any transcript source that disappeared before it was fully ingested,
and any transcript generation replaced (REC-07) while an ingest marker held part
of it; ingest MUST audit and count each when it finds it (I6).

### REC-09

- Pri: P0
- Ver: T
- Traces: I1, I6, I10

Event content above a threshold (`payload.threshold_bytes`, default 8 KiB) MUST
be stored in the payload store under a name from which no one off this node can
confirm a guess at the content, with the event carrying a preview (default ≤ 512
bytes), the reference and the commitment.
Payload writes MUST be atomic (write, fsync, rename).
Where an event's content is kept MUST NOT change any derived artifact (I10), and
stored content that cannot be read back MUST be an error, never counted as
absent (I6).

### REC-10

- Pri: P0
- Ver: T
- Traces: I10

Each writer's events MUST form their own hash chain: each event stores a
collision-resistant hash of `prev_hash` and the canonical encoding of its
header, where `prev_hash` is the writer's previous event and the header contains
only the address, kind, provenance class, `prev_hash`, the heads of the other
writers' logs the writer had seen, and the commitment.
Order across writers is causal, never wall-clock.

### REC-11

- Pri: P0
- Ver: T
- Traces: I10

Event text, including payload text, MUST be full-text indexed with ranked search,
up to an indexing cap of 1 MiB per event, by SQLite FTS5's `unicode61` tokenizer
with `remove_diacritics 2`.
This specification fixes both values: no settings key and no state of a node MAY
change either, so the same writer logs always give the same search index.

### REC-12

- Pri: P0
- Ver: T
- Traces: I10

Within one transcript source, events MUST be appended in transcript order.
Transcript timestamps MUST be preserved as metadata; `seq` alone defines order.
A line without a transcript timestamp MUST be stored without one, never with
ingestion time.

### REC-13

- Pri: P0
- Ver: T
- Traces: I1, I9

The harness session's MCP server MUST ingest its transcripts, the main agent's
and each subagent's, as the harness appends to them (NFR-15), once it holds its
session binding: the harness session's id and transcript path, taken only from
what a `SessionStart` hook handler of its own harness process kept in the home
and resolved under SEC-18; before that it MUST ingest nothing as witnessed.
It MUST watch by polling or the platform's file-change facility, opening no
socket (I4), and open each path without following a symlink swapped in after
SEC-18's check.
It MUST leave an ingest marker at its ingest position whenever it stops short of
a transcript's end, from which the next MCP server for that transcript or
`parinn ingest` MUST resume.
Since the MCP server parses untrusted lines while it holds run-seat keys
(SEC-10), its transcript parser MUST be fuzzed (ENG-07) and free of unsafe code
(ENG-16) before this requirement ships.
Each event a hook input makes MUST be appended at the transcript offset where
its hook fired.
Each stop that leaves a remainder MUST be audited, by the next MCP server or
`parinn ingest` when it finds the marker if the server could not, under a named
counter that is not a failure counter, shown by `parinn status`.

### REC-14

- Pri: P1
- Ver: T
- Traces: I1

ParleyInn SHOULD ingest Claude Agent SDK transcripts from configurable
transcript roots.

### REC-15

- Pri: P1
- Ver: T
- Traces: I1, I5

ParleyInn SHOULD support retention policies (`retention_policy.*`) per room and
provenance class, executed as purges the node records naming the policy behind
each range, each audited and counted (SEC-22).
An event MUST age from the first time mark after it in causal order, a
structural event the node records at intervals, never from a transcript
timestamp.
A prompt commitment, kept outside every segment (PRV-08), MUST age from the
first time mark not earlier than its hook, by the policy for the `user` class in
the personal room, where its harness session's main run has its run seat,
whatever other room that run joins, or by the one for every room until ingest
records that run.
Its erasure (SEC-31) is the node's own act and changes no derived artifact, as a
prompt match is an event of its own (I10).
The default policy MUST retain everything.

### REC-16

- Pri: P2
- Ver: D
- Traces: I1

ParleyInn MAY ingest Claude Managed Agents event history.

### REC-17

- Pri: P0
- Ver: T
- Traces: I1, I5, I10

Every event MUST carry a commitment `C`, a hiding, binding commitment to the
canonical content under `k_e`, a random per-event secret of at least 256 bits
kept with the content, never in the chained header.
The hash chain, every tombstone, every replicated or exported structure and,
once REC-18 ships, every seal MUST refer to event content, including its
structural fields, only through `C`, but for the structural fields, provenance
and recorder a tombstone keeps under ADM-07.
Purge and redaction on import MUST erase `k_e` with the content.

### REC-18

- Pri: P1
- Ver: T
- Traces: I6, I10

Every writer MUST be sealed with its seat key over the writer id, a `seq` and the
chain head at that `seq`: a short-term seal is one Ed25519 signature, a
long-term seal (REC-30) carries a second, post-quantum one.
`parinn verify` MUST check every seal against the seat key that made it, each
signature of a long-term seal included, and exit 3 on a mismatch.
Events after a writer's newest seal MUST be shown and recalled as unsigned.
`parinn verify`, `parinn status`, the room view and the recall envelope MUST show
each address range's seal class, `unsigned`, `short-term sealed` or
`long-term sealed`, that of the strongest seal covering it, and that seal.
Two seals of different kinds at one chain head are never equivocation (PEER-10).

### REC-19

- Pri: P1
- Ver: T
- Traces: I1, I6

A witnessed run's MCP server MUST seal each of its run seats' writers but the
seat ingest starts, covering the hook handlers' appends, within 2 s† of any
unsealed append and when the run stops; a paired phone MUST seal its device
seat's writer (open: OQ-39), and the core every other writer, within 2 s† of any
unsealed append, never after each append (open: OQ-40, who holds the key);
`parinn ingest` MUST append, even while that server runs, to one run seat it
starts beside each run seat it extends, which every later `parinn ingest`
extends, in that seat's room, naming it, taking over its role and sharing its
add where it has one (beside a personal-room seat, a member while that seat is),
whose key the core MUST keep like a device seat's, and which only the key that
certified the run seat it names, or the key a rotation names in its place
(PRV-12), MAY certify, by a seat certificate naming it an ingest seat beside
that run seat (PRV-11, PRV-13); a subagent's seat has the role of its main run's
seat it names (LANE-23), and any other seat naming a run seat, such as one with
a key minted for a lost one (SEC-27), MUST share no add or role; after a node
identity change (REC-24), or once a key such a seat needs is missing (SEC-10),
`parinn ingest` MUST append what remains of a run recorded before it to such a
seat in the personal room, certified by a device key or token key that makes its
writer `witnessed` (PRV-13), by a seat certificate naming it an ingest seat.
Until a witnessed run's MCP server holds its run-seat key, the hook handlers
MUST append nothing for that run, holding what they observed at the transcript's
ingest marker, at the offset where its hook fired, for the MCP server to append
once it does; a run no MCP server serves MUST reach the record only through
`parinn ingest` (REC-22), and each harness session for whose `SessionStart` hook
observation no MCP server took the session binding within 30 s†, which the first
of each later hook handler of that harness session, `parinn status` and `parinn
ingest` to find it MUST count and audit as a failure, once, saying whether any
MCP server has taken a session binding on this node (`parinn status` MUST say so
too), each run whose harness session ends before any MCP server holds its
run-seat key, and each run whose MCP server stopped with part of its transcript
past an ingest marker, MUST be counted and audited until its events reach the
record (I6), each earlier wait only audited. A writer MUST close its open
segment at every turn end and subagent end its transcripts record, at its
harness session's end, and at least every 30 s† while a run is active. `parinn
verify` and `parinn status` MUST report every writer chain ended without a
closed segment.

### REC-20

- Pri: P1
- Ver: T
- Traces: I1

At every turn end its run's transcript records, at its harness session's end, at
every hand-back and branch-head rewrite, ParleyInn MUST record a worktree
checkpoint with provenance `file`: the checked-out commit id, the branch, and a
redacted diff of tracked and non-ignored untracked files against the previous
worktree checkpoint, stored as a payload.
A rewrite MUST keep the replaced head.
ParleyInn MUST obtain the worktree state and git data inside the core, within
SEC-18, leaving the rest to an ingest marker.

### REC-21

- Pri: P1
- Ver: T
- Traces: I6, I10

Every segment MUST carry a format version.
A node MUST refuse and audit a segment whose version it does not support, and
MUST NOT rewrite it.
A refused segment, whatever refuses it (PRV-09, PRV-13, SEC-25, ADM-15, ADM-06),
MUST also be recorded as a structural event in this node's device seat in its
personal room, once per writer and reason, when that writer's segment is first
refused for that reason; the event MUST carry only the writer id, the refused
seq range, the segment's digest and a typed reason, never the segment's content
or free text.
Later refusals of that writer for that reason MUST only be counted and audited.
`parinn rebuild` MUST only read these events and MUST append none (I10).

### REC-22

- Pri: P1
- Ver: T
- Traces: I1, I2

Events `parinn ingest` appends, even past an ingest marker, MUST derive origin
`ingested` (PRV-13) and carry the transcript source and ingest position, shown
on every surface, never as witnessed.
Such events MUST be untrusted whatever their class.
The principal's own transcripts from outside the transcript roots MUST become
ingested runs in its personal room, never a foreign room, and only when the
principal names the path on `parinn ingest --path` at a terminal (OWN-12), an
explicit widening principal act (OWN-11, SEC-18) allowed once the path is
resolved, symlinks included, to a regular file, its lines redacted; that act
MUST also cover reading the path again while an ingest marker holds lines of it
(REC-04), and no later read; a path from hook input or a transcript line MUST
NOT make one.

### REC-23

- Pri: P2
- Ver: T
- Traces: I2, I4, I6

ParleyInn MUST import a room bundle only from a local file or a git ref already
fetched into a local clone, never by fetching a URL.
Import MUST verify the exporter's device-key signature against the bundle's
principal key, and its seals and chains as received, across every withheld or
redacted event from its retained header, then apply the importing principal's
SEC-08 rules before storing, erasing the commitment key of every redacted event,
and record both verifications.
Imported events MUST form a foreign room unless that room is one of the
importing principal's rooms.
A bundle that continues a foreign room's writer chain this node holds, under the
same principal key, MUST be accepted; one that forks such a chain, or claims a
writer of this node or, under another principal key, a room of this node's
principal, MUST be refused; each MUST be audited.

### REC-24

- Pri: P1
- Ver: T
- Traces: I1, I8, I10

A seat key MUST be bound to the node it was generated on.
Node identity MUST be checked before each start's first append, from the machine
id: systemd's on Linux, the `gethostuuid(2)` UUID on macOS, the `MachineGuid` on
Windows.
It is a hint that a seat key is active in one home only; PEER-10 refuses a
second event at one (writer, seq) and, once seals ship, marks the writer.
An unavailable value MUST count as a changed identity once only, though
ParleyInn MAY first retry within the hook budgets; a key missing from where
SEC-10 keeps it MUST NOT, its earlier events staying recorded.
On a changed identity, ParleyInn MUST mint a new device key, or use a token key
a fresh access token carries, never one used before, and new seat keys, each a
new seat and writer (SEC-27), keep the personal room's id, audit and count the
change (OPS-01), record a structural node identity change event in the new
device seat in the personal room, carrying only the old and new keys'
fingerprints and the chain head of the key event log it leaves (PRV-12),
followed by the new key's inception, both counting only as PRV-16 says, append
nothing under an old key, and carry over earlier events only as ADM-06 says.
Until PRV-10 ships, every room the home held MUST still count as its
principal's, its old seats as that principal's member seats.
The new seat's writer MUST read origin `peer` until a confirm that names the new
key's inception counts under PRV-16; confirms are M7's (§12.2), so before they
ship origin stays `peer` after an identity change.

### REC-25

- Pri: P1
- Ver: T
- Traces: I1, I10

Each writer MUST keep at most 48 stored segments per day of activity: ParleyInn
MUST merge a writer's closed segments later, outside every hook budget, keeping
every seal verifiable once REC-18 ships.
Merging MUST NOT change any address, commitment or chain head.

### REC-26

- Pri: P0
- Ver: T
- Traces: I1, I2, I6

The core MUST check each transcript line and each hook input against the shape
recorded for its harness version: a known line type, the keys that type needs,
and a version among the supported ones (NFR-11).
A line of a type no supported version records MUST be stored as REC-05's
`unparsed` event; any other line that fails MUST be kept whole, redacted, as an
untrusted `harness_text` event, never classified by its fields; a hook input
that fails MUST get the empty answer NFR-06 gives.
Each MUST be counted and audited as format drift and shown by `parinn status`,
and ingest MUST go on.
A line that would be classified `user` or `harness_meta` MUST match its recorded
shape exactly, with no key beyond those recorded; unknown keys MAY be tolerated
only on lines classified untrusted (NFR-11).
The shapes MUST be generated from the recorded fixtures (ENG-17).

### REC-27

- Pri: P1
- Ver: T
- Traces: I1, I2, I4, I6, I9

Before and after each `Bash` tool call of a planned check (ENG-42), ParleyInn
MUST record a worktree match: a structural hook observation of the call's
tool-use id, the hook input's `agent_id` when present, the checked-out commit
id, its tree id, and whether the worktree matches that commit (`matches`,
`differs` or `unknown`), read inside the core within its hook budget, SEC-18
governing where the read starts and stays; a symbolic link inside the worktree
MUST be hashed as its target text, never followed.
A `Bash` call MUST count as a planned check's only when its `command` equals
exactly the command `parinn result-receipt plan` gives for a check entry of
the default branch's list of checks, its entry digest included; any other `Bash`
call MUST record no worktree match.
The one exception is a `Bash` call whose command holds to a planned check's
grammar but whose planned check cannot be decided, for want of the worktree or
of the default branch's list of checks: it MUST record `unknown` on that side,
and count and audit why (I6).
The handler MUST read that list from the git objects of the default branch's
tip at the relative path the command's `--checks` names, never the worktree,
stopping at the hook budget's deadline and at 16 MiB an object.
The match MUST cover the worktree's tracked and non-ignored untracked files
only; a change to an ignored file is not seen.
When the state cannot be decided, it MUST record `unknown`, never `matches`, and
count and audit why (I6); a planned check's call that runs in the background
MUST record `unknown` before and after it.
Its hook handler MUST write nothing to the agent: no output, nothing on stderr
and exit 0 on every path, so nothing it records reaches the model (ASM-02); for
a `Bash` call that is no planned check it MUST record nothing and exit at once.
A planned check's result MUST be bound to its commit's tree only as LANE-05
says: exactly one worktree match before its call and one after it both say
`matches` for that commit and tree, no other tool call of any run in that
worktree ran between them, as REC-29 decides, and none run in the background is
still running; otherwise its tree MUST be `unbound`, as it is when a side of its
call has no worktree match or more than one.
A match counts only when it names the call's run and tool-use id, the run being
a subagent's when the hook input carries its `agent_id` (ASM-24), else its
harness session's main run.
Within the check's run, `seq` alone orders its tool calls, and a call with no
tool result, or run in the background with no completion event (REC-28), still
runs; ENG-42 reports each `unbound` result to be run again.
ParleyInn MUST NOT install the hooks that record worktree matches until
recordings on a supported Claude Code release show that their empty answer with
exit 0 puts nothing where the model reads it (ASM-02).

### REC-28

- Pri: P1
- Ver: T
- Traces: I1, I2, I6, I9, I10

Each `SessionStart` hook observation, a harness session's start observation, and
each worktree match MUST keep the worktree digest of the worktree its harness
session's `cwd` resolves to: LANE-02's keyed digest of its resolved root path,
with the fingerprint of the device key whose secret keys it, never the path,
and none when the `cwd` resolves to no worktree or not within the hook budget,
or the home holds no device key yet.
A `SessionEnd` hook handler MUST record the harness session's end observation, a
structural hook observation keeping no field of its input but the harness
session, never its `reason`, and MUST write nothing to the agent: no output,
nothing on stderr and exit 0 on every path, failing open within its hook budget
(I9).
Each start observation, end observation and worktree match MUST keep its hook
order: its place among the hook observations this node's hook handlers recorded,
taken under one lock across the home's processes while its hook runs, increasing
and never reused on this node; one whose hook order cannot be taken within its
hook budget MUST keep none, counted and audited (I6).
A worktree digest and a hook order MUST be kept as structural fields of the hook
observation's event in the writer log that records it (REC-19), so REC-29 reads
them from the writer logs alone (I10).
Ingest MUST record a structural completion event naming the tool-use id that a
background-end line's opening field names (ASM-25), only from a background-end
line (Claude Code: `promptSource` `system` with `origin.kind`
`task-notification`); no `queue-operation` line, no line classified `user` and
no other text MAY record one, and a background-end line whose opening fields do
not read as ASM-25 says MUST record none, counted and audited as format drift
(REC-26).
ParleyInn MUST NOT install the `SessionEnd` hook until recordings on a supported
Claude Code release show that its empty answer with exit 0 puts nothing where
the model reads it (ASM-23).

### REC-29

- Pri: P1
- Ver: T
- Traces: I2, I6, I10

A tool call of a run other than a planned check's MUST count as running between
the check's two worktree matches (REC-27) unless the record's structure shows
one of these, transcript timestamps never counting (REC-12): (a) its harness
session is in another worktree, every start observation of it keeping a worktree
digest under the device key of the check's worktree matches that differs from
the one both of them keep (REC-28); (b) its harness session did not run between
them, its latest start or end observation before the check's first worktree
match in hook order being an end observation, or it having none and a start
observation after the second, and none of its start observations lying between
the two; or (c) its run and the check's run descend, through parent links naming
their parent's tool call (REC-02), from one run, in whose run seat's writer each
tool call of the other run, or the call it descends from, and the check's call,
or the call the check's run descends from, are ordered, one answered before the
other is made, a foreground `Agent` call being answered by its tool result and a
call run in the background by its completion event (REC-28).
A bookkeeping line, one that matches exactly the recorded shape of a line type
the harness writes of its own requests to the model and its harness session's
state (Claude Code: `api-request-blob` and the like), every key that shape needs
and none beyond those it allows, MUST count as holding no tool call and no tool
result, whatever copy of one it holds; any other line of such a type MUST count
each `tool_use` block it seems to hold as a tool call that names none and runs
on, as a line that drifts does (REC-26).
A run reached through a parent link MUST count under (c) only when it and every
run below it hold no call run in the background, so an interim background-end
line ends nothing (ASM-25).
A continued subagent's run (REC-02) MUST count as holding a call run in the
background, so no result in it, or in a run reached through it, binds as clean
under (c), and (c) shows no check apart from it.
Whatever else holds, a call run in the background with no completion event, in
any run this node holds, MUST count as still running.
A run of a harness session with no start observation, such as one only
`parinn ingest` recorded, MUST count as in the check's worktree and running.
A parent link that names no tool call, and a start observation, end observation
or worktree match with no hook order, MUST order nothing. A run's tool calls
MUST be ordered by `seq` only within one writer: a tool call of the check's run,
or of the run both descend from under (c), in a writer other than the one that
holds the call it is ordered against MUST count as running between the matches.
Under (c), a run reached through a parent link is ordered by the call it
descends from, not by its own calls.
Each result another run leaves `unbound` MUST be reported with why, naming that
run by its writers, never by transcript text, and counted and audited under
`result_receipt_unbound` (ENG-42, I6); the decision MUST read only the writer
logs and the node's key set, never a clock or the disk (I10).

### REC-30

- Pri: P1
- Ver: T
- Traces: I6, I8, I10

A long-term seal MUST be a seal (REC-18) holding two signatures over the same
bytes, Ed25519 and a post-quantum one, in a list that names each signature's
algorithm; its signed bytes MUST name the algorithm set, so that no signature
can be stripped, and the seat certificate of its seat key, or a seat-key
rotation (PRV-19), MUST name that set and cover every public key in it.
A writer MUST make a long-term seal at its run's stop, at a seat-key rotation
and before a range leaves the node in a peer offer, a bundle, a backup or an
export, and, while it is active, at an interval a setting names: 5 min† by
default, never above 1 h†, which managed policy MAY fix.
A long-term seal MUST never delay a short-term seal: one whose signing fails or
overruns its budget MUST be counted and audited (I6), the writer keeps making
short-term seals, and the next trigger tries again.
The post-quantum algorithm MUST be a setting, in configuration, naming a
registry entry, ML-DSA-87 until SLH-DSA-128s joins the registry under its own
accepted ADR; a change MUST be a seat-key rotation, seals made before it MUST
stay verifiable, and a verifier MUST refuse a seal whose algorithm set its key
does not declare, or from which a signature is removed, counting and
auditing each refusal (I6). Managed policy MAY fix the setting.
A long-term seal covers every event of its writer through its chain head, so it
covers what each earlier seal's head covers; the earlier seals are not signed
over, and dropping one loses nothing a long-term seal covers. `parinn status`
MUST show, per writer, the age of its oldest short-term seal newer than its
newest long-term seal, computed when shown and never stored.

### REC-31

- Pri: P1
- Ver: T
- Traces: I1, I10

Every digest the record's hash chain, commitments, seals and canonical digests
use MUST be SHA-384 and name its hash, so that a change of hash is a new
algorithm id and an encoding version recorded in `meta`, never a silent
reinterpretation; the registry MUST reserve SHA3-384 and SHA-512. A segment's
digest (REC-21) is among them, and a digest that PRV-13 names keeps its
hash until an ADR under ENG-29 moves it; the audit
chain's (OPS-02), a result receipt's and the release executable's digests are
not the record's and keep SHA-256 until a requirement of their own moves them. A
verifier MUST refuse a digest whose hash it does not know or that `meta` does
not record, and count and audit each refusal (I6),
the command exiting 3.

### REC-32

- Pri: P0
- Ver: T
- Traces: I1, I6, I8, I10

The hash chain, commitments and signed bytes of the record, and the canonical
digest of every derived artifact, MUST use one canonical encoding: the
MessagePack encoding of the structured value, as §8.3 fixes it.
The audit chain (OPS-02) and result receipts (ENG-42) are not under this rule.
Every digest and signature of the record MUST be taken over an encoding of the
decoded value, never over bytes as received.
Decoding MUST be lossless and strict: decoding a value's encoding gives that
value, and a decoder MUST refuse bytes that are not that encoding, as an encoder
MUST refuse a value that has none, counting and auditing each refusal (I6).
Decoding MUST stay within the limits §8.3 sets whatever the bytes hold, and no
limit MAY drop event content (I1).
