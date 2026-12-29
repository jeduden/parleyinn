---
title: "5. Functional requirements: administration, memory and observability"
summary: >-
  Normative functional requirements for administration and lifecycle
  (ADM), the boundary to durable memory (MEM) and observability (OPS).
  Part of §5.
---
# 5. Functional requirements: administration, memory and observability

## 5.8 Administration and lifecycle (ADM)

### ADM-01

- Pri: P0
- Ver: D
- Traces: I7

ParleyInn MUST be distributable as a Claude Code plugin that registers its hook
handlers and MCP server, together with the core executable.

### ADM-02

- Pri: P0
- Ver: T
- Traces: I7, I6, I1

`parinn install` MUST display a diff of every harness configuration change and
require confirmation or `--yes`.
When the principal installs ParleyInn on a node by any supported path
(`parinn install`, the plugin or the managed install path), its device seat
there MUST record the create room act of the node's personal room as its first
act, at ParleyInn's first start there. `parinn uninstall` MUST need a terminal
(OWN-12) and, before it removes the hook registrations, record the widening
principal act turning capture off (OWN-11); when ParleyInn refuses that act
(OWN-22, SEC-22), `parinn uninstall` MUST change nothing, name why, with any
open residual risks and the runs that leave them open, audit the refusal and
point to the harness's own plugin removal.
Otherwise it MUST list every artifact any ParleyInn component created (hook,
plugin and MCP registrations, LANE-28's commit hook, room-view secrets, launcher
endpoints, seat and device keys, enrollments, every other file ParleyInn wrote
outside the store, whose content only the purge it offers removes (ADM-07)),
offer to remove each, reverse exactly the harness configuration changes
`install` made, and audit what it left. It MUST show each of those changes, and
that it turns capture off, before it makes any.
Capture is off once a principal act in the node's current device seat turns it
off, and on again once a later one there turns it on, each noted in the audit
log (OPS-07): an act before a node identity change, or in a restored copy, turns
nothing off until the principal takes it on the node again (ADM-06).
While capture is off, however ParleyInn was installed, this node's hook handlers
and MCP servers, running ones included, MUST record none of its runs' events and
no run end, and leave no ingest marker, whatever LMK-01, REC-13, REC-19 and
PRV-08 ask. A hook handler MUST still return its restore block, and an MCP
server MUST still serve tool calls under no run, as PRV-14 allows, recording
each recall (RCL-07) and each pin candidate (PIN-02) in the device seat.
Turning capture off removes no event from any writer. What the node's agents see
or produce meanwhile is an I1 exception until ingest records it from the
transcripts: once capture is on again, live ingest MUST record each from its
ingest position on; `parinn ingest` MUST record those of any harness session,
also while it is off (REC-22). No hook observation or prompt commitment, which
no agent sees, is made, so no prompt typed then counts as matched (PRV-08).
Recording that does not start is no operation that is dropped or fails (OPS-01):
the act's audit entry shows it, and `parinn install`, and `parinn status` even
when it fails, MUST say that capture is off and what turns it on, or that
nothing does once the device key is gone (I6).
When ParleyInn cannot read whether it is on, a hook handler MUST hold nothing,
an MCP server MUST go by what it read last, so that a passing fault loses no
event (I1), ingesting nothing before that, and `parinn install`, and a failing
`parinn status` whose home opens, MUST say so, each audited and counted as
`capture_unread` (I6), a server's as one failure until it reads it again.

### ADM-03

- Pri: P0
- Ver: T
- Traces: I7

ParleyInn MUST detect the harness's managed settings and MUST NOT write to or
override them.
Installation through the harness's managed settings or the runner image MUST be
supported and documented.

### ADM-04

- Pri: P0
- Ver: T
- Traces: I6, I7

Every settings layer MUST be TOML with strict validation: unknown keys, type
errors and out-of-range values MUST fail with an error naming the key and the
problem.
Defaults apply first, then configuration, repository configuration and managed
policy, which overrides all three.
Managed policy MUST be read from a documented system path per OS that the
principal cannot write.
When that file or its directory is writable by the principal, or the file is
unparsable or invalid, ParleyInn MUST refuse to start a B1–B3 component, keep
the core recording, and audit and count the condition.
A settings change that adds, edits or unpins a pin or otherwise removes one from
a restore block, as lowering the pin budget does, changes the deployment mode or
a retention policy, loosens redaction, recall scope, rule levels or hold
windows, turns flags off, or turns on a B1–B3 component MUST apply only from
managed policy, which never turns a B1–B3 component on, or from the principal's
configuration once the widening principal act accepting it records its digest
and each pin it adds, edits or unpins as its device seat's pin act, so active
pins derive from the record (I10); until then each setting it changes MUST stand
as it stood, while any other change that only tightens, such as turning a B1–B3
component off, needs no acceptance.
Repository configuration MUST only tighten (SEC-11): a key of it making a change
this row holds MUST be ignored, audited and counted.
While the principal's configuration or the repository configuration fails
validation, the settings that decide what is stored, the principal's redaction
patterns among them, are unknown, so `parinn ingest` MUST refuse to record,
audited and counted, and leave the transcript for an ingest once the layer is
fixed (SEC-08, I1).
A token-key-only node signs no principal act (PRV-10), so only managed policy
makes such a change there (open: OQ-06).

### ADM-05

- Pri: P0
- Ver: T
- Traces: I1

From 1.0.0 on, a change to a segment's format version or the store's schema
version MUST come with a versioned forward-only migration from the format and
schema versions of every earlier release at or after 1.0.0, preceded by an
automatic verified backup under ADM-06.
Before 1.0.0 such a change MUST raise the format or schema version in place,
with no migration.
ParleyInn MUST refuse to open a segment or store with a newer version than it
supports, and one with an older version that no migration covers: before 1.0.0
every older one, and from 1.0.0 on one written by a release before 1.0.0.
Each refusal MUST be audited, counted and named in the output, and MUST leave
the segment or store unchanged, so the release that wrote it still reads it
(I1).

### ADM-06

- Pri: P0
- Ver: T
- Traces: I1, I6

`parinn backup create` MUST capture the closed segments, the open segment up to
its newest event (under a fresh seal once REC-18 ships), the payload store,
derived artifacts and the audit log with its hash chain as one consistent copy,
without seat, device, token, recovery or at-rest keys, and record each backup as
an audited event.
A backup restore MUST be a widening principal act that records a `minted anew`
counting only as PRV-16 says, none of its effects on origin taking effect until
it counts, names, before it is confirmed, each pin of the copy that will not
restore once its events count as received, verify the copy and its audit chain
with `parinn verify`, reinstate the segments and payloads the copy contains,
reapply every purge, revocation, quarantine, unpin, unstamp and rule level
tightening recorded after the backup was taken or refuse, start a new seat and
writer under SEC-27 for every local writer the copy contains, give no run of
this node a seat from its first event in the personal room of a copy another
node made (LANE-01; open: OQ-45), count as foreign every room of such a copy the
node did not hold until PRV-10 ships or a verified seal keeps its events
(OQ-48), never append to a reinstated writer's log or reuse a `seq`, refuse each
segment of the copy holding an event that differs from one the node holds at its
address (REC-21), keep the copy's verified audit log as a read-only archive that
`parinn audit` shows, naming its chain head in the node's audit log and deriving
no counter from it, and pass `parinn verify` afterwards.
A node's record from before its node identity changed (REC-24), and a backup
copy's, MUST carry over to it thus, even on the node that made the copy: each of
their events MUST count as received and not recorded on the node, each deriving
origin `peer` or `bundle` (PRV-13), never `witnessed`, so PRV-02 trusts it only
as a received event (I2, I8); each quarantine in force in either, whichever node
made the copy, MUST stay in force on the node until a release there, as its
principal's own, recorded in its home, a copy's applied by the restore as its
principal applies a quarantine request (SEC-12, PEER-11, I5); of the other
principal acts in either, each cut or neutral one in force MUST keep its effect
until undone on the node, and no widening one, a configuration acceptance
(ADM-04) included, MAY take effect on the node until its principal takes it
there again (open: OQ-48); and every derived artifact MUST derive from the
writer logs the node holds and its key set, none reinstated from the copy
(ADM-08, I10).

### ADM-07

- Pri: P0
- Ver: T
- Traces: I1, I5, I6

`parinn purge` MUST delete the selected scope (room, run, seat or writer,
author, address range, time window, or provenance class) from the closed
segments, events, search index, derived artifacts and payload store, erase the
commitment key and payload reference of every purged event and every copy SEC-31
names, append a tombstone per purged range containing only addresses, counts,
reason and a digest over the purged events' commitments (the chained headers
keep each commitment), and the structural fields, provenance and recorder of
each purged act, tombstone and event the key set holds, never its text, so that
room state, the key set, the quarantine set and every other derived artifact
derive as before but for the purged content, recompute the consumed-prefix hash
of each transcript source with a purged line, with the bytes of each purged or
refused transcript line zeroed, or, where its transcript cannot be read or no
longer holds what the stored hash covers, store a hash that confirms nothing,
audited and counted, which `parinn verify` then reports as ADM-09 says, so only
each such line's position, length and the harness's own `uuid` remain, changing
only ParleyInn's own record of the source, its ingest position's hash and
recorded positions, never the harness's transcript file (SEC-31), and vacuum the
store so that, once the purge completes, SEC-31's rule on residue holds, and
rewrite the affected segments, keeping their seals verifiable once REC-18 ships.
Every purge, by the principal, under a retention policy or by an applied erasure
request, MUST append one audit-log entry for each range it purged, naming its
scope, that range, its reason and the principal act or retention policy behind
it, never purged content.
A purge under a retention policy, which is no principal act, MUST owe
these entries, and one, with a count, for each kind of content it erased outside
every range (SEC-31), recorded in the transaction that erases, each naming the
purge by its number among the store's purges and counted (SEC-22). They stay
owed and are appended as OPS-07 says, and
`parinn doctor` MUST exit non-zero, whatever counters were acknowledged, and
give the number of each purge that still owes one.
No purge scope MAY cover an arrival event, a node identity change event, a key
event or a certificate record, which hold no content and from which origin
derives (PRV-13, REC-24, PRV-12, PRV-16).
A purge whose scope holds an ingest marker or a run REC-19 counts MUST be
refused, audited and counted, naming each, until `parinn ingest` brings them in.
A purge a kill stops after its erasure is recorded MUST stay pending as SEC-31
says, and the next `parinn purge`, `parinn ingest` or `parinn rebuild` MUST
finish it before its own work, audited and counted as a failed operation while a
step still cannot finish (OPS-01).
Its purged events' search index entries MAY remain in the store's files until it
completes, but no search MAY match a purged event (RCL-02), and `parinn doctor`
and the Needs you queue show the purge pending (SEC-31). `parinn uninstall` MUST
offer purge.

### ADM-08

- Pri: P0
- Ver: T
- Traces: I10

`parinn rebuild` MUST first finish a purge pending under SEC-31 (ADM-07), then
regenerate all derived artifacts from the record, and a subsequent
`parinn verify` MUST confirm that each is identical in content to its state
before rebuild, by its canonical digest (§8.3), which no storage layout,
insertion history or arrival order affects. `parinn verify` MUST also fail when
the store's own integrity check fails, when the search index disagrees with the
event text it indexes, but for the entries of a purge pending under SEC-31 and
an index it could not derive again within its deadline, both of which ADM-09
reports unchecked instead, or when the store holds a schema object ParleyInn
does not ship. `parinn verify` MUST re-derive every derived artifact and compare
its canonical digest with the stored artifact's, and MUST fail while a setting
SEC-31's rule on residue needs is off.
No derived artifact's canonical digest, and no digest of any part of one, MAY be
written to the audit log, a log, a receipt, a backup or an export, or leave the
node; one kept between `parinn rebuild` and `parinn verify` MUST be erased once
verify completes and by any purge whose events it covers, after which verify
MUST name that purge and not report the comparison passed.
Every read that builds a restore block, recall result, landmark, view or export
MUST order its output by values, never by storage order.
Derived artifacts MUST depend only on the set of writer logs held and the node's
key set, never on the order in which logs or segments arrived.

### ADM-09

- Pri: P0
- Ver: T
- Traces: I1, I6, I10

`parinn verify` MUST check transcript source completeness, hash-chain integrity,
payload integrity, and derived-artifact consistency, exiting non-zero on any
failure.
A source past its ingest position MUST be reported as short of its end, and fail
only when no running MCP server holds its session binding (REC-13), which the
core checks, or it disappeared or was replaced first (REC-07, REC-08); a source
a running MCP server's live ingest reads counts as held by it before that ingest
has left any ingest marker.
A source an ingest stopped short of, which left an ingest marker at its position
(REC-13), does not fail verify, so that a kill during ingestion leaves a record
that verifies (ENG-06).
That marker MUST stop counting once it is more than 10 minutes old while no
running MCP server holds the source, and the source then fails as one no running
MCP server holds; its age is the difference, either way, between the node's wall
clock when verify runs and the time on it when ingest last left the marker, by
starting the source's generation or moving its ingest position.
A running MCP server holds a source while its start marker names the source and
the server holds that start marker's lock.
Verify MUST hash each recorded source's bytes up to its ingest position again,
zeroing the bytes of each purged or refused transcript line (SEC-31), and fail a
source that holds fewer bytes or whose hash differs from its consumed-prefix
hash (I1).
A source a purge left a hash that confirms nothing (ADM-07) so fails, as
replaced, while its transcript is there, until `parinn ingest` starts a new
transcript generation of it (REC-07); once its transcript is gone, it fails only
if it disappeared before it was fully ingested (REC-08). `parinn verify` MUST
name the failed check, one of transcript source completeness, hash chain,
payload integrity and derived artifact consistency, which also covers a schema
object ParleyInn does not ship and a search index that differs from what the
record derives or ranks otherwise than a new one does. `parinn verify` MUST NOT
repair what it checks.
A purge pending under SEC-31, killed or timed out (ADM-07), MUST NOT fail
verify: verify MUST report it pending while any residue is left, naming its
residue and each range whose search index entries the purge has still to remove,
audit it and count it once per verify run as a failed operation (OPS-01), leave
those ranges' search index entries unchecked, and check every other search index
entry and the rest of the record as when no purge is pending, so that a kill
during a purge or a rebuild leaves a record that verifies (ENG-06).
A search index verify cannot derive again within its deadline (ENG-03) MUST be
reported unchecked, neither passed nor failed, and audited and counted as timed
out.

### ADM-10

- Pri: P0
- Ver: T
- Traces: I7

`parinn doctor` MUST be read-only by default. `parinn doctor --fix` MUST show
each change before applying it.

### ADM-11

- Pri: P0
- Ver: T
- Traces: I6

`parinn status` MUST show store locations, sizes, schema version, deployment
mode, non-zero failure counters, and each setting of the principal's
configuration waiting for acceptance (ADM-04).
It MUST say, per OS, whether node identity is checked (REC-24) and that
PEER-10's refusal of a second event at one (writer, seq) covers the segments the
node holds, that the `equivocated` mark waits for seals (REC-18) and that the
check between peers arrives with the peer network (I6).

### ADM-12

- Pri: P1
- Ver: T
- Traces: I2

`parinn export --trusted-only` SHOULD write trusted events with full provenance
as JSONL, and MUST NOT write a quarantined one (SEC-12) or the free text of a
cut or neutral principal act (OWN-11), each of which its review step shows as
withheld (SEC-26).

### ADM-13

- Pri: P0
- Ver: T
- Traces: I7

ParleyInn MUST NOT write to any git repository or worktree (objects, refs,
notes, git configuration, git hooks or files), except the harness settings file
that `parinn install --scope project` writes after confirmation, the commit
hook, and the launcher's fresh checkouts and new worktrees outside the run's
worktree, adding no ref to its repository.

### ADM-14

- Pri: P1
- Ver: T
- Traces: I1, I5

`parinn purge` MUST accept a seat scope and `--principal <principal>`.

### ADM-15

- Pri: P1
- Ver: T
- Traces: I6, I9, I1

ParleyInn MUST enforce configurable quotas (`quota.*`) per room, node, writer
received from a peer, peer and worktree checkpoint, refuse and audit anything
received over one, recording each refused segment as REC-21 says, and never drop
an accepted event to free space.
This node's own recording over a quota MUST raise a failure counter and a Needs
you item and keep recording.
Its first crossing of each quota, at each limit set for it, MUST be recorded as
a structural event in this node's device seat in its personal room, carrying
only the quota's key, its scope and that limit, and the Needs you item MUST
derive from that event; `parinn rebuild` MUST only read these events and MUST
append none (I10).

### ADM-16

- Pri: P1
- Ver: T
- Traces: I6

`parinn status` and `parinn doctor` MUST report, for every B1–B3 component:
whether managed policy permits it, whether it runs, and its failure counters;
for peers, the sync lag per writer; every writer chain ended without a closed
segment; and each boundary's state and whether managed policy disables it.

### ADM-17

- Pri: P1
- Ver: T
- Traces: I2

The commands ParleyInn installs for its hooks and its MCP server, with their
arguments and environment, by any path (ADM-01, ADM-02), MUST carry no secret
and no record content, and MUST spell no path under the OS user's home
directory, naming the core executable through the plugin's root variable, else
on `PATH`, and `parinn doctor` MUST report the executable each resolves to and
fail when it is not the installed one: the harness may show a failing hook's
command where the model reads it (ASM-02).

## 5.9 Boundary to durable memory (MEM)

### MEM-01

- Pri: P0
- Ver: I, T
- Traces: I2

ParleyInn MUST NOT promote record content into any long-term memory, summary
store, or cross-room store.

### MEM-02

- Pri: P1
- Ver: I
- Traces: I2

Downstream memory systems SHOULD consume ParleyInn only through ADM-12.

## 5.10 Observability (OPS)

### OPS-01

- Pri: P0
- Ver: T
- Traces: I6

Every failed, dropped, rejected, redacted, timed-out, truncated or coalesced
operation MUST be recorded by an entry of the audit log and increment a named
counter derived from it.
One entry MAY stand for many like cases only when they are one operation,
degraded by one rule or cause in the same second. It MUST then name both, and
give the number of cases and that one second, which is when the first, the last
and so all of them happened (I6): grouping loses no case's time. The counter
MUST rise by that number, and by one for an entry that gives none.

### OPS-02

- Pri: P0
- Ver: T
- Traces: I6

The audit log MUST be append-only JSONL with its own hash chain, created `0600`,
rotated with chain continuation. ParleyInn MUST NOT change or remove a byte it
wrote to it.
An audit entry counts as written once its line break is. What an append that was
cut short, by a crash or a full disk, leaves after a file's last line break is an
unfinished entry. It MUST stay as it is. The log MUST continue in its next file,
whose first entry names the file, the length and the SHA-256 of every unfinished
entry since the last whole one, never their bytes, and increments a counter.
Until then `parinn doctor` MUST exit non-zero, whatever counters were
acknowledged, and name the file.
A check of the audit log MUST fail on an unfinished entry that no entry notes as
it is, and on a note of one the log does not keep. A whole line MUST NOT be taken
for an unfinished entry: a check MUST fail on one that is no entry or that breaks
the chain, and while the last whole line is no entry the log MUST take none.
The files before a new one MUST be flushed to disk before it is written.

### OPS-03

- Pri: P0
- Ver: T
- Traces: I6

`parinn doctor` MUST exit non-zero while any failure counter has increased since
the node's principal last acknowledged them (`parinn counter ack`).
It MUST also exit non-zero, whatever counters were acknowledged, and
`parinn status` MUST show it, while the device key's recovery key, until it
leaves the node (PRV-17), is missing from its key store entry, cannot be read,
or does not match the digest the device key's newest key event commits to
(PRV-12).

### OPS-04

- Pri: P1
- Ver: T
- Traces: I6

ParleyInn SHOULD provide `parinn canary`, which writes a canary event through
capture's ingest path (REC-13), recalls it through MCP and exits non-zero on
failure.

### OPS-05

- Pri: P1
- Ver: T
- Traces: I2, I4

ParleyInn SHOULD emit structured logs (JSON) to a file or stderr, but a hook
handler MUST log only to the home's log file and write nothing to stderr (§9.1).
ParleyInn itself MUST NOT ship logs anywhere.

### OPS-06

- Pri: P1
- Ver: T
- Traces: I6

Every B1–B3 component MUST append every operation OPS-01 names to the home's
audit log and increment its named counter.
No failure MAY be visible only in a browser.

### OPS-07

- Pri: P0
- Ver: T
- Traces: I6

The component that takes a principal act on the node MUST record, in the one
transaction that records the act, each audit entry the act owes, and then append
it to the audit log. The entry names the act's address, the operation and, in
fixed text, what the act did, never the act's content, and increments no
counter. A purge by a principal act owes ADM-07's entries instead, one for
each range it purged and one, with a count, for each kind of content it erased
outside every range (SEC-31), each naming the act's address.
An entry MUST stay owed until the audit log holds it, flushed to disk. The next
command that takes a principal act, `parinn ingest` and `parinn rebuild` MUST
append every entry still owed, and the audit log MUST take each entry once,
whenever a process is killed.
When the audit log takes no entry, the act stands and the operation MUST fail,
naming the act's address. `parinn doctor` MUST exit non-zero, whatever counters
were acknowledged, and give the number and the addresses of the acts that still
owe an entry.
