---
title: "5. Functional requirements: provenance and trust"
summary: >-
  Normative functional requirements for provenance and trust (PRV):
  provenance classes, the trusted sources, deployment mode, writers,
  and the keys and certificates that tie seats to principals. Part of
  §5.
---
# 5. Functional requirements: provenance and trust

## 5.2 Provenance and trust (PRV)

### PRV-01

- Pri: P0
- Ver: T
- Traces: I2

Every event MUST carry its writer and exactly one provenance class from this
closed set: `user`, `assistant`, `tool_call`, `tool_result:<tool>`, `web`,
`mcp:<server>`, `file`, `subagent_result`, `harness_meta`, `harness_text`,
`operator`, `post`, `summary`, `structural`, `unparsed`.
Hook observations, seat-key rotations (SEC-27), key events and certificate
records (PRV-12, PRV-16), tombstones, canary events (OPS-04), backup events
(ADM-06), arrival events (PRV-13), node identity change events (REC-24),
refused-segment events (REC-21), completion events (REC-28) and time marks
(REC-15) MUST carry `structural`, posts `post`, room summaries `summary`, and
every other room act its seat's pin class. Run ends, which the MCP
server records, MUST carry `structural` too, their content only the cause and
the addresses LMK-01 names, never a transcript line's text.

### PRV-02

- Pri: P0
- Ver: T
- Traces: I2, I8

The default trust policy MUST classify as `trusted` only the trusted sources: on
the recording node only, its `operator` and structural events in writers of
origin `witnessed` (PRV-13; hook observations only as PRV-08 allows), the
`harness_meta` events its launcher recorded, and, while `node.deployment_mode`
is `interactive` and no run on the node leaves R3 or R8 open, the `user` events
matched to a prompt whose hook handler found the attended mark (PRV-08, PRV-04);
once PRV-10 ships, principal acts a device key the agent's principal certified
signed, and posts and pins from device seats it certified, within its scope;
and, once PRV-10 ships, for one principal's agents, the posts and pins its trust
grant covers and the pin versions that principal stamped; in a foreign room,
only its device-seat pins, stamped versions and the pins PIN-10 keeps restoring
there after a leave, kick or bar.
Every other event, every `ingested` or `summary` one included, MUST be
`untrusted`, and so MUST the free text a cut or neutral principal act carries,
such as a stated reason, whatever its event's trust level (OWN-11).
Trust levels MUST derive per event, principal and reading node from provenance,
origin (reading `bundle` as `peer`), recorder, writer, recorded deployment mode,
the node's key set and that principal's stamps and trust grants, what the
principal signed deriving alike on all its nodes.
A widening principal act, but the risk acceptance itself (OWN-11), MUST take
effect in any derived artifact only when the sandbox states and risk acceptance
recorded with it permitted it under OWN-22, and, where an authenticator was
required, its stored presence proof verifies; `parinn verify` MUST report every
widening act that fails either.

### PRV-03

- Pri: P0
- Ver: T
- Traces: I2

`tool_call`, `harness_text` and unstamped `assistant` text MUST be untrusted.

### PRV-04

- Pri: P0
- Ver: T
- Traces: I2

The deployment mode (`node.deployment_mode`) MUST be `automation` by default, in
which `user` is untrusted. `interactive` MUST be an explicit opt-in in the
principal's configuration (ADM-04), and ParleyInn MUST NOT infer it.
Each `UserPromptSubmit` hook handler MUST record in its hook observation, as a
structural field, whether it found the harness's attended mark (ASM-22); a
`user` event matched to a prompt whose hook handler found none MUST stay
untrusted, as under `automation`, audited and counted.
The mark MUST only keep `user` untrusted, never make an event trusted, and
ParleyInn MUST NOT read it from the MCP server's environment, which inherits
whatever started the harness.

### PRV-05

- Pri: P0
- Ver: T
- Traces: I2

A settings layer MUST NOT be able to classify any provenance class as trusted
beyond PRV-02.

### PRV-06

- Pri: P0
- Ver: T
- Traces: I2

Every derived artifact MUST record the events it derives from and be untrusted
if any is untrusted or it holds the free text of a cut or neutral principal act
(OWN-11), except its sanitized structural fields.

### PRV-07

- Pri: P1
- Ver: T
- Traces: I5, I6

ParleyInn SHOULD flag (`flag.enabled`) untrusted events that contain
instruction-like content: imperatives directed to an assistant or AI, chat-role
or system markers, tool-call syntax, invisible or bidirectional Unicode, and
base64 or similarly encoded blocks above a size threshold.
Flags MUST NOT block storage; an event's flag MUST be set when it is recorded
and kept with it, so a later `flag.enabled` change re-flags no earlier event
(I10).
Flagged events MUST carry the flag in recall results and be listable via
`parinn audit --flagged`.

### PRV-08

- Pri: P0
- Ver: T
- Traces: I2

ParleyInn MUST derive an event's provenance from its transcript line's
structural fields (line, attachment and content block type, `isMeta`, and the
tool call a tool result answers), never from its `renderedRole`.
A transcript line MUST be classified `user` only when it contains text typed at
the harness's own input, within PRV-15's limits; a tool result is not, and an
`isMeta` line, command output the harness writes as a `user` line, a line the
launcher carried in (LANE-14) and free text a line carries outside a message
MUST be untrusted `harness_text`, never `harness_meta`.
Any other text marker inside content MAY move an event to an untrusted class and
MUST NOT move it to a trusted one.
A line MUST be classified `user` only when it marks its prompt as the harness's
own input, not one the harness wrote (`promptSource` `typed` or `sdk`, not
`system`, on Claude Code 2.1.296); a line marked `system` MUST be untrusted
`harness_text`.
A `UserPromptSubmit` hook handler MUST keep, as a structural hook observation,
only the hook input's `prompt_id` and a prompt commitment: a commitment to the
prompt's redacted text under its own random key of at least 256 bits, kept only
on this node, outside every segment, backup and export, and erased with the
commitment; a hook input without a `prompt_id` keeps none; a tool call's hook
observation MUST keep only REC-27's and REC-28's structural fields, and an end
observation only REC-28's, each with its harness session and run, never the
command, a path, a branch name or the tool response.
The first line carrying a prompt commitment's `prompt_id` MUST use up that
commitment, whatever its `promptSource`, and counts as matched only when it
marks the prompt as typed (`typed`, never `sdk`) and its redacted text matches;
every later line carrying that `prompt_id` MUST be untrusted, counted and
audited as a conflict.
OWN-22 alone decides which risks a run leaves open: until OQ-40's open part
closes every run does, as do OS-user processes no run of this node records;
after that, unless its node's own core signed and enforces a state over a
measurement or claim a certified device key endorsed (OWN-22, PRV-10).
The condition holds for a `user` event when, in causal order between its prompt
commitment and its match, no run on the node that leaves R3 or R8 open was
active, a run with no recorded end counting as active (I10).
While any run on the node leaves R3 or R8 open, no `user` event MAY be trusted,
matched or not, and every hook observation MUST be untrusted, its sanitized
structural fields still usable (PRV-06).
Each prompt match MUST be recorded as a structural event naming the `user` event
and its `prompt_id`, so trust derives from the record alone (I10); purge erases
prompt commitments as SEC-31 says.
A structural event that ingest derives from a transcript line, such as a
compaction, a prompt match or a completion event (REC-28), MUST be trusted only
for its sanitized structural fields (PRV-06).

### PRV-09

- Pri: P0
- Ver: T
- Traces: I2, I8

An event's writer MUST be derived from the key that verifiably signed or wrote
it on this node, never from a field in the event or bundle.
ParleyInn MUST refuse and audit any imported or received event or segment that
claims a writer of this node but one a backup restore reinstates (ADM-06), or
whose verified key is not the seat key of a writer the bundle or peer declared,
recording each refused segment as REC-21 says.

### PRV-10

- Pri: P1
- Ver: T, I
- Traces: I2, I8

A person, another service account or managed policy listing it MUST certify a
service account's principal key, marking whether the account relays text others
wrote, an unmarked listing counting as relaying, and only that certifier MAY
revoke it, managed policy by no longer listing it; a service-account certificate
MUST count only once the certified principal key countersigns it, and each
managed-policy listing and each removal MUST be recorded as a structural event
that enters the key set of the node that recorded it from its machine's managed
policy, and another node's only once the listed principal key countersigns the
listing, a removal wherever the listing it ends entered (open for another
principal's node: OQ-41); only a principal key never certified counts as a
person's.
A principal key, never kept by a ParleyInn component, MUST certify each device
key with a device scope and a maximum rule level. On a token-key-only node, its
token key MUST certify each seat key in place of a device key (PRV-11). A
device, token or seat certificate MUST count only once the key it certifies
countersigns it, and a key whose countersigned certificates chain it to two
principal keys MUST chain to neither, its seat a member of no room (LANE-25).
Revoking an access token MUST revoke every seat key its token key certified.
A principal act another node's device key signed, or a post or pin from a device
seat it certified, MUST be trusted only when that key chains, never through
another principal key, to the principal key of this node's principal, or, for a
post or pin, of a principal its trust grant covers, the act, post or pin lies
within the scope and the rule level, and no revocation refuses it.
A revocation MUST name, for each writer whose seat key the revoked key is or
certified, itself or through a token key, the last `seq` it accepts and the
chain head there; a writer it does not name has no accepted event. Every node
MUST refuse each event past that `seq`, and every event of a writer whose chain
head there differs, whatever arrived first. Of the revocations of one key that
count (open: OQ-63), the lowest `seq` MUST hold for each writer, one not naming
the writer being lowest. An event so refused that the node already held MUST
stay in its record, untrusted, shown as past the revocation, and count in no
derived artifact but the search index, which recall reads. A key or certificate
the revoked key issued MUST count only when an accepted event records it. A
revocation MUST keep the class OWN-11 gives it, and MUST be widening when naming
a writer's last `seq` removes a pin from a restore block. Before it is
confirmed, a revocation MUST show which pins and acts this node holds that it
stops counting. Revocations MUST be signed events that replicate like any other
(open for another principal's node: OQ-41). A paired phone's scope MUST be
limited to reading and to allowing or denying held permission requests. A paired
phone's device key MUST certify its device seat's key (open: OQ-39). A
token-key-only node MUST sign no principal or expire acts, and every pin it
writes MUST restore only once stamped. This requirement MUST pass a recorded I2
security review before it ships.

### PRV-11

- Pri: P0
- Ver: T, I
- Traces: I2, I8

From the first release, the node's device key MUST certify each seat key the
node uses with a seat certificate scoped to the seat's room and naming its seat
kind, `run` or `device`, and whether it is an ingest seat (PRV-13),
countersigned by the seat key, when the seat starts; ParleyInn MUST show and
mark a seat's kind only from its seat certificate.
A seat certificate a device key made before a principal key certified that key
MUST stay valid once one does (PRV-10).
This requirement MUST pass a recorded I2 security review before it ships.

### PRV-12

- Pri: P0
- Ver: T, I
- Traces: I2, I6, I10

A node's device keys, or on a token-key-only node its token keys, MUST form key
event logs: hash-linked chains of the key events of SEC-10, each committing by
digest to its recovery key and recorded in a device seat of the
personal room that a key of its key event log certified.
Only key events this node recorded, none an arrival event names, count; key
events from before a node identity change that counts count only to find the
genesis log and follow it to the key the node identity change event names.
Every signature ParleyInn makes names its kind (key event, confirm, choose,
reject, seat certificate), so one kind never verifies as another.
A key event MUST carry only its kind, the key's fingerprint, the digest of its
recovery key, the digest of the key event it follows, the
fingerprint of each key it replaces and its signatures; a rotation also its
recovery key's public keys; a rotation, a `minted anew` and a `revoked` also, per
key event log it continues, replaces or revokes in, the chain head of the device
seat writer that recorded that key event log's newest key event; a `recovered`
the digest of the newest key event of the key event log it joins; a
`token key adopted` its token certificate, scoped to this node's personal room
and naming the token key it succeeds, if any (PEER-06).
A node identity change event (REC-24) MUST likewise carry that chain head for
the key event log it leaves.
An inception (`minted`, `token key adopted`, `minted anew`) follows no key
event.
The genesis log's inception is the first event of the device seat that created
the personal room; a `minted` or `token key adopted` following a node identity
change event in its writer replaces the key that event names; a `minted anew`
replaces the missing device key it names, or, named by a backup restore's
principal act, every earlier key event log (ADM-06).
A rotation (`rotated`, `recovered`) MUST be signed by the recovery key the key
event it follows committed to and name as the new key one freshly minted, never
the recovery key; a `rotated` MUST also be signed by the key it replaces; a
`recovered` MUST name a `minted anew` that replaced its key event log's newest
key, joining that inception's key event log to its own, after which no rotation
the joined inception's recovery key signs counts.
A `revoked` MUST be signed by the revoked key, its committed recovery key or,
once PRV-10 ships, the principal key certifying it.
In the order the hash links give, a key event that breaks these rules, a chain
head naming no event of its writer, an inception whose replaced key a later key
event of that key's key event log follows unless a `recovered` names it, and a
`minted anew` whose chain head precedes a certificate record or key event of the
replaced key in that writer, are void; ParleyInn MUST report the last as
tampering.
This requirement MUST pass a recorded I2 security review before it ships.

### PRV-13

- Pri: P0
- Ver: T, I
- Traces: I2, I10

The first time this node accepts a sealed range by a way it has not accepted it
before, from a peer, a paired phone, a bundle or a backup restore, it MUST
record a structural arrival event in its device seat in its personal room,
carrying only the writer id, the seq range, a digest of the range's chained
headers (REC-10), never of its content, and how it arrived (`bundle` for a
bundle, `peer` for every other way); the range MUST be stored only together with
its arrival event, in one transaction.
A range holding only arrival events another node recorded MUST cause no arrival
event.
A range that extends a writer of this node's own, other than one a backup
restore reinstated or one recorded before its node identity changed, MUST be
refused, audited and counted (REC-21).
An event's origin (RCL-09) MUST derive from the record and the node's key set
alone, in this order: `bundle` when an arrival event this node recorded names it
arriving in a bundle, `peer` when another arrival event this node recorded names
it; otherwise `ingested` for an event in the writer of a seat `parinn ingest`
started or minted, whose seat certificate MUST name it an ingest seat (REC-19,
REC-22); otherwise `witnessed`; otherwise `peer`.
An arrival event counts, an ingest seat counts and a writer reads `witnessed`
only when a key of this node's own certified the seat it is in: a key of this
node's own, whose certificate record for that seat counts (PRV-16).
No stored origin value, no origin another node derived, and no quarantine or its
release (SEC-12) MAY decide it. `parinn rebuild` MUST only read arrival events
and MUST append none (I10).
This requirement MUST pass a recorded I2 security review before it ships.

### PRV-14

- Pri: P0
- Ver: T
- Traces: I2, I6

The harness session's MCP server MUST find the run that made each tool call only
by the transcript line carrying the call's tool-use id: among the tool-use ids
its ingest has read (REC-13), or by waiting for ingest to read that line, at
most 2 s†.
It MUST NOT take the run from the call's arguments or from any other field of
the call.
While its ingest serves runs, a call whose run it cannot find, because the call
carries no tool-use id, no line carries the id within that bound, or lines of
two runs carry it, or one run's line carries it and its ingest could not, within
that bound, read every line the harness session's transcripts held when it found
that one, MUST be refused with an explicit error, counted per cause,
audited and shown by `parinn status`, and never served under a guessed run.
While its ingest serves none, because the server holds no session binding yet
(REC-13) or capture is off (ADM-02), there is no run to find: it MUST look for
no line and serve the call under no run, and MUST refuse, audit and count one
that needs a run, such as a recall in the scope `run` (RCL-05) or a room act.
Each call MUST be logged through redaction (OPS-05) with its tool-use id, the
run found, the cause it was refused for or that it was served under no run, and
how long it waited (OQ-54).

### PRV-15

- Pri: P0
- Ver: T
- Traces: I2

Until a structural observation of a harness session's process ancestry is
recorded, none of its lines MAY be classified `user`.
A transcript line classified `harness_meta` MUST be untrusted, its sanitized
structural fields staying usable (PRV-06); only the `harness_meta` the launcher
records is trusted (PRV-02), and while any run on the node leaves R3 open, none
counts as the launcher's; when OWN-22 lets a state lift that, only the
`harness_meta` the launcher records counts (PRV-02).
Every `attachment` line MUST be untrusted, whatever its attachment type or
`renderedRole`: `file` for a file's text it carries, `mcp:<server>` for an MCP
server's, else `harness_text`.
A subagent's delegated task, which its transcript carries as a `user` line, MUST
be classified untrusted `harness_text`, never `user` (OWN-24).
So MUST the input of a harness session whose process descends from a run's tool
call, which the hook handlers MUST tell from their own process ancestry, read
inside the core, any harness process among their ancestors making the session
nested, recorded as a structural hook observation; a marker the harness sets,
where spike S1 confirms one, MAY name the starting run.

### PRV-16

- Pri: P0
- Ver: T, I
- Traces: I2, I6, I10

An inception other than the genesis log's counts only once a `recovered` joins
it, a confirm names it, or, for a token key, the device key that made its
predecessor's token certificate made its own; until then it replaces nothing and
certifies no `witnessed` writer.
A confirm, choose or reject (`parinn key-event-log confirm|choose|reject`) MUST
count only when it carries an OWN-11 presence proof bound to its digest, or is
signed by a key that counts independently of the key event log it names: another
device key of the principal once PRV-10 ships, a confirmation key a recorded
managed-policy listing names (SEC-22), or, for a reject or a choose keeping its
own side, never a confirm, the key the inception replaces; otherwise it counts
for nothing, audited and counted.
Each takes effect whatever origin its own writer derives, and a confirm and a
reject of one inception that neither follows are a duplicity in which the reject
holds until a choose.
A reject, a cut principal act, voids an inception no confirm or `recovered` has
counted, voids a node identity change event the key it replaces signs it for,
and acknowledges a named void key event.
A node identity change event voided so stops nothing.
The current key event log is the genesis log, followed through its rotations and
the counting inception that replaces its newest key.
A key of this node's own (PRV-13) is a key of the current key event log from the
last inception following a node identity change event or, if none, from its
genesis inception, on; a key a rotation or counting `minted anew` replaced, for
its certificate records at or before the chain head that replaced it; or a key
of a key event log a `recovered` joined.
Each seat certificate such a key makes MUST be recorded by its digest in a
certificate record, in the device seat writer that recorded its key event log's
newest key event, within the `SessionStart` hook budget (NFR-01), and counts
only at or before the chain head of any rotation, counting `minted anew` or
counting `revoked` of its key.
Two newest key events of one key event log, two counting inceptions replacing
one key, or two node identity change events leaving one key event log, are a
duplicity: no key of a key event following it MAY certify a `witnessed` writer
until a choose names the key event to keep or a reject or rotation voids the
other.
This requirement MUST pass a recorded I2 security review before it ships.

### PRV-17

- Pri: P0
- Ver: T, I
- Traces: I2, I6, I10

Checking that a key is missing and recording a key event, node identity change
event or certificate record MUST happen under one lock across a home's
processes, re-reading the key event logs under it, and no hook handler MAY wait
on that lock or the key store beyond its budget (I9).
A locked or unreachable key store MUST NOT count as a missing key: appends wait
at an ingest marker, counted and audited.
A recovery key MUST be a composite of an Ed25519 key and an ML-DSA-87 key, and
the digest a key event commits to MUST name its hash, SHA-384, and cover the
algorithm set and every public key, in the order the set names them, so that no
recovery key starts classical-only and a rotation reveals every public key it
committed to.
A rotation or revocation a recovery key signs MUST carry a valid signature from
every key of the composite over the same bytes, or it is void.
Where an authenticator is enrolled, the public key of each half of the
composite it holds MUST come from it, that half's private key never on the
node; ParleyInn mints and keeps only the halves it cannot hold, as it does
without an authenticator.
Otherwise ParleyInn MUST mint it with each inception and rotation and keep it in
its own entry, never logged, exported, backed up or placed in a segment, until
it leaves the node: where a recorded managed-policy listing names a recipient
key and directory (SEC-22), at once, encrypted to that recipient key in a new
file there, audited; otherwise by `parinn recovery-key write`, a widening
principal act at the controlling terminal, which writes it once to a new file
outside every worktree and the ParleyInn home, created exclusively and readable
only by the principal's OS user, encrypted under a key a memory-hard function
derives from a passphrase typed twice, its parameters in the file, reads it
back, checks it against the committed digest and only then erases it from the
node; that principal act MUST NOT name the file. `parinn device-key rotate` MUST
read the recovery key, check it, sign, and, where no authenticator supplies it,
write a new recovery key in the same act.
A token key's recovery key MUST be minted and kept by the node that issued its
access token, the access token carrying only its digest, and erased there once
the expire act ending that access token is recorded or it is revoked; a later
access token (`parinn access-token rotate`) carries the rotation that node
signed, never the recovery key.
This requirement MUST pass a recorded I2 security review before it ships.

### PRV-18

- Pri: P0
- Ver: T, I
- Traces: I2, I6, I10

Before a confirm, choose, reject or `recovered` takes effect, ParleyInn MUST
show the device seat that recorded each inception it concerns, whether the key
that inception replaces is still in the key store, each certificate record after
its chain head and each pin that would start or stop restoring, with its text
escaped; a `recovered` MUST name its `minted anew` by digest and is refused
while more than one waits.
ParleyInn MUST audit every key event, node identity change event and change of
the current key event log, and audit and count every void key event, uncounted
certificate record, refused confirm, choose or reject, failed or interrupted
recovery-key write or read, failed certificate record, interrupted rotation,
wait on the lock or key store, and duplicity. `parinn verify` MUST exit non-zero
on a void key event no reject acknowledged or on a duplicity; `parinn status`
MUST show each, an inception or node identity change event awaiting a confirm or
reject and a recovery key awaiting `parinn recovery-key write`; and
`parinn doctor` MUST exit non-zero, whatever counters were acknowledged, while
an inception awaits a confirm, a duplicity stands, an unacknowledged void key
event exists or appends wait on the key store.
Once VIEW-05, VIEW-08 and PIN-10 ship, the Needs you queue MUST hold each as a
Q2 item in the personal room, offering reject before confirm, and a recovery key
awaiting `parinn recovery-key write` as a Q3 item; Catch up MUST list each key
event and change of the current key event log, counting by room the writers
whose origin it changed; and each restore block MUST name by id, with one of the
fixed reason classes `inception unconfirmed`, `duplicity` and
`node identity changed`, every pin of the run's principal it withholds because
of a key event, node identity change event or certificate record.
This requirement MUST pass a recorded I2 security review before it ships.

### PRV-19

- Pri: P0
- Ver: T, I
- Traces: I2, I6, I8, I10

A device key, principal key or token key, and every other key that makes a
signature of a format ParleyInn defines that a node verifies, a confirmation
key, a sandbox signer key and a CI key among them, MUST be a composite of an
Ed25519 key and an ML-DSA-87 key, and its fingerprint MUST cover
both; a seat key that signs only the two exceptions below need not be one, and a
composite seat key's post-quantum half is of an algorithm REC-30's registry
names.
Every signature whose format ParleyInn defines, a seat, device, token or
service-account certificate, a key event, a principal act, a room act, a result
receipt and a long-term seal (REC-30) among them, MUST be a hybrid signature:
an Ed25519 and a post-quantum signature over the same bytes, each naming its
algorithm, the bytes naming the algorithm set.
The only exceptions are a short-term seal (REC-18) and a seat key's
countersignature of its seat certificate, which proves possession only; trust
in a seat key MUST rest on the certifying device or token key's hybrid signature
on its seat certificate.
A seat key that makes any other signature MUST be a composite, and its seat
certificate, or a seat-key rotation carrying the replaced seat key's own Ed25519
and post-quantum signatures beside the new key's (SEC-27), MUST cover both its
public keys; no declaration the seat key alone signs adds one.
A signature of a third party's format, such as the pull-request author's commit
signature on a commit or an authenticator's presence proof, is not one ParleyInn
defines, and neither is the commit-signing signature on LANE-15's binding
statement; a node MUST NOT reject any of these as Ed25519-only.
A node MUST reject an Ed25519-only object: one of a format ParleyInn defines,
but for those exceptions, whose signature lacks its post-quantum half, or
whose signing key's declared algorithm set has no post-quantum algorithm.
It MUST take the set a signature needs from what the signing key declared, never
from the signed object, and accept a hybrid signature only when every signature
of that set verifies over the same bytes under its public key; no setting,
managed policy included, MAY let an Ed25519-only object be accepted.
A rejected object MUST take no effect, and each rejection MUST be counted and
audited (I6).
A sealed range another node or a paired phone made MUST be covered through its
head by a long-term seal (REC-30), or it is rejected the same way.
A line of the device key list (ENG-42) MUST carry both public keys, each naming
its algorithm, and `parinn result-receipt check` (ENG-44) MUST refuse a receipt,
token certificate or line that is Ed25519-only, counting and naming it.
This requirement MUST pass a recorded I2 security review before it ships.
[ADR-2612220801](../adr/ADR-2612220801-reject-ed25519-only-objects.md)
records the decision.
