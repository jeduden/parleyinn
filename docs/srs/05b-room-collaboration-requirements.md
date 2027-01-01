---
title: "5. Functional requirements: room collaboration"
summary: >-
  Room acts, roles, pins and linked issues (LANE). Part of §5.11.
---
# 5. Functional requirements: room collaboration

## 5.11 Room (LANE), continued

### LANE-16

- Pri: P1
- Ver: T
- Traces: I2, I4, I10

A room's capabilities MUST be exactly: read (the conversation, pins, branches,
diffs, results and evidence); role request; post; link; pin, edit and unpin;
list removal of any pin but the intent or a verdict; summary request and room
summary; work (on any branch the room names); present and pick; kick, bar,
unbar, mute and unmute; and set title, labels and assignments.
Its roles MUST be exactly: viewer, with read, a role request and a summary
request; contributor, with read, a summary request, post, link, present, pin,
edit and unpin of its own pins, and work; and moderator, with a contributor's
capabilities plus a list removal, kick, bar, unbar, mute, unmute, pick, and
setting title, labels and assignments.
The contributor and moderator roles MUST always exist.
The owner's device seat, but a paired phone's, MUST have every capability, for
room acts and the principal acts that need one, but writing a room summary, and
editing and unpinning only pins its principal wrote from a device seat that do
not restore unstamped; its agents' run seats MUST have only their role and any
appointment.
Only the owner MAY give seats roles, a run seat never the moderator role, except
that an appointment MAY make a run seat or another principal's device seat
moderator: a widening principal act of the owner, or, but for the facilitator,
of a principal whose device seat has the moderator role by role assignment,
which its appointer or the owner MAY revoke by a cut principal act.
An appointed moderator MUST have moderator capabilities only within SEC-32's
limits and MUST NOT appoint.
Only the facilitator MAY write room summaries.
No role MAY follow from joining or from presence hints, but a subagent's
(LANE-23); the owner's act joining its own run MUST assign that seat
contributor.
A mute MUST withhold every capability but read, from one seat or the whole room,
never the owner's device seats; a whole-room mute leaves posting to the roles
its room settings name.
Except the owner's device seats, the seat ingest starts, with its run seat's
role, and a subagent's seat, with its main run's seat's role (LANE-23), a seat
with no role assignment or appointment MUST be a viewer, but a run's
personal-room seat and its seat in a room it created MUST have the contributor
role, and a paired phone's personal-room seat none, reading within its device
scope.
ParleyInn MUST check every room act against the seat's role and the room state,
and create room, join, a join request and leave against admission and the add
instead, as a deterministic function of the record, and MUST NOT call a model to
decide one.
The room view MUST show each seat its role and capabilities.

### LANE-17

- Pri: P1
- Ver: T
- Traces: I6, I8

Every room MUST show its visibility in every client: private; shared with the
room's principals, with each principal's petname and the role of each of its
seats; published, with each bundle; and stored on blind peers.
A change of visibility MUST be the owner's widening principal act, and the
node's principal MUST publish a room, or enroll a blind peer for it, only as its
visibility allows.
A personal room MUST stay private, with no invite or admission change.

### LANE-18

- Pri: P2
- Ver: T
- Traces: I2, I8

The owner MAY invite (open: OQ-42) through an invite link carrying a one-time
access token, a role and an expiry, issued as a widening principal act.
The access token MUST bind to the invited principal key at first use, and the
invite MUST then take effect under LANE-10's review step.
A used or expired access token MUST be refused and audited.
Having an invite link MUST NOT reveal any room content before the invite takes
effect.

### LANE-19

- Pri: P1
- Ver: T
- Traces: I1, I6

While a run and its subagents share a worktree, ParleyInn MUST attribute each
tool-call edit to its subagent.
A worktree checkpoint hunk that more than one subagent could have produced MUST
be marked ambiguous and name the candidates.
When two subagents edit the same file concurrently, ParleyInn MUST raise a Needs
you item naming both.
A result marked `unbound` MUST name the edits that unbound it.

### LANE-20

- Pri: P1
- Ver: T
- Traces: I2, I3

A room MAY have an intent: a goal and acceptance criteria, each criterion with a
stable id, and optionally the paths the room is meant to change; a criterion MAY
name a check's command.
The intent MUST be stored as the room's lead pin, listed before every other pin:
a pin of type `intent`, each version authored by the owner's device seat at that
time, at the highest priority.
It MUST be set or revised only by the owner's widening principal act.
A revision MUST be an edit, adding a pin version with its version number and its
diff against the version before.
The intent MUST reach a restore block only as that pin, verbatim with its
version, under PIN-10.
An agent MAY propose an intent or a criterion through `pin_candidate_propose`,
and a harness skill's call MUST count as that agent's own proposal, never as a
principal act; the proposal MUST stay an untrusted pin candidate until the owner
confirms it, exactly as shown, by a widening principal act that makes it a new
version of the room's intent pin.

### LANE-21

- Pri: P1
- Ver: T
- Traces: I2, I10

Every result MUST name the intent version in force when the turn that produced
it began, else at its recording event, in causal order.
A result MAY be linked to the criteria it concerns by criterion links, each
naming the intent version its criterion belongs to, only within the result's own
room; one a run seat made MUST be shown as a run seat's and MUST NOT change the
result's evidence class.
ParleyInn MUST NOT derive a criterion link from event text.
A run's results MUST trace to another room's intent only through delegation: a
delegated task MUST carry the address of the delegating room's intent version.
An edit to a path outside the intent's paths MUST be marked `outside intent`,
derived from structural fields only.

### LANE-22

- Pri: P2
- Ver: T
- Traces: I2, I10

Every principal with a seat in the room MUST see the same intent versions,
results, criterion links and verdicts.
A verdict by a person whose device seat in the room has the pin capability MUST
be a `verdict` pin, that person's principal act under their own key, bound
(OWN-27), and shown beside every other verdict with its author's petname and
role, or owner, never merged into one.
Only the owner MAY change the intent.
Any other seat MAY propose a revision in a post, which reaches the owner's
agents only through the owner.

### LANE-23

- Pri: P1
- Ver: T
- Traces: I2, I6, I8, I10

Until PRV-10 ships, a room MUST admit no seat of another principal, and
admission, invites, bars and the owner's protection, which name principal keys,
apply only once it ships (open: OQ-42).
A run MUST join a room only when its own principal asks for the join or accepts
it, both widening principal acts, and only as the room's admission permits,
which the owner's principal key always satisfies; joining any room MUST stay
explicit.
Either act MUST say that it covers branches the room names later and every
subagent of the run's harness session, later ones included; its principal
surface MUST list each that harness session has, with whether it joins.
A join request MUST be a room act of the run's personal-room seat naming the
room, needing that acceptance unless its principal asked, an ask covering only
the run seat whose key its MCP server then holds and the subagents that join
under it; a device seat MUST join only by its principal's own act at a principal
surface, or by its node before recording there any event LANE-01 routes to that
node's device seat, without admission when its principal has a member seat
there, else on a widening principal act, and a paired phone never joins.
ParleyInn MAY suggest joining a run to a room that names its worktree's branch,
and MUST NOT join it without that acceptance.
A subagent MUST join only under its harness session's main run's join, with the
role of that run's seat, no appointment and no join request of its own: each
room that run joined where its MCP server holds the key of that run's member
seat, as soon as that server holds the subagent's run-seat key too.
A refused join MUST be audited and counted.
A join MUST be recorded as a room act signed by the seat key the seat joins
with, certified by a seat certificate that chains to its principal key, and a
subagent's MUST name the main run's seat it joins under.
The seat id MUST be derived from the room's id and that seat key.
For a run, ParleyInn MUST return the id to its harness session's MCP server.
ParleyInn MUST keep no run-to-seat table, deriving a run's seats only from its
personal-room seat, the create room and join acts its seats' writers record, and
the seats naming one of its seats, except that a subagent's seat, which names
its main run's, is that subagent's own.
A subagent that joins MUST get its own seat id, as MUST any other joining run; a
seat its principal adds again after a kick or a leave MUST keep its seat id and
writer.
Every seat MUST be shown by its id and the seat kind its seat certificate names,
never by a name it claims.
A person who acts from several devices MUST appear as several device seats, and
every client MUST show the seats whose keys chain to one principal key grouped
under that principal and, for a person, under each device.
A leave, kick or bar MUST be a recorded room act after which acts under that id
are refused until LANE-25 admits it again; the id stays in the room's history.

### LANE-24

- Pri: P1
- Ver: T
- Traces: I2, I6, I8

Every room act MUST name its seat id and be signed with that seat's one current
seat key.
A link act MUST add one range link, branch link, criterion link or issue link.
Pin, edit, unpin and list removal as room acts MUST change no restore block.
ParleyInn MUST verify the signature, mark the act with that id and its seat
certificate's seat kind, and check the act under LANE-16 before recording it.
An act whose signature does not match the id it names, whose seat is no longer a
member, or which the seat's capabilities do not permit MUST be refused, audited
and counted, with an explicit error to its caller.
Every room act MUST arrive as a typed call; no act MAY be taken from the text of
a post or a pin.
A room act MUST NOT be classed under OWN-11 and MUST NOT on its own widen what
reaches an agent; only principal acts MAY.
The seat key MUST be kept only as SEC-10 allows (open: OQ-40) and MUST NOT enter
any model's context.

### LANE-25

- Pri: P1
- Ver: T
- Traces: I6, I8, I10

A seat MUST be a member of a room only while its add stands and no bar covers
it; an add is its create room act, a join its own principal asked for or
accepted that the room's admission admitted, a device seat's join without
admission, or, for the seat ingest starts, its run seat's add, one for both; a
run's personal-room seat is a member from the run's first event, the seat ingest
starts beside it while that seat is, a paired phone's device seat there from its
pairing, and a device seat a new key started there from its first event, each
with no add.
Only a seat's own principal MAY add it.
A kick MUST revoke the current add.
No one MAY kick, bar or mute the owner or any key that chains to the owner's
principal key.
A bar MUST name a principal key (open: OQ-42) and MUST cover every key that
chains to it through device, token or seat certificates only; it MUST record its
setter, reason, optional expiry and private note, and MUST be lifted only by an
unbar from its setter where SEC-32 permits, the setter's appointer or the owner,
or by an expire act.
A mute MAY carry an expiry the same way.
Once its clock passes the expiry of a bar, a mute or a handover offer, the
setter's or offerer's node MUST record that expire act; while it has not,
another node of its principal or of the owner MAY (open: OQ-41), and no other
node's expire act MAY end it.
Before PRV-10 ships, only a delegation or acceptance grant or an access token
MAY set an expiry (OWN-23, PEER-05).
The expire act MUST be signed with the recording node's device key (PRV-10); it
MUST end only a bar, mute, offer, access token (PEER-05) or delegation or
acceptance grant (OWN-23, OWN-26) whose original act set that expiry, and
duplicates MUST count as one.
No derivation MAY read a clock.
A moderator whose role assignment or appointment was revoked MUST write no
further bars.
Any standing bar MUST win, whoever set it.
Membership MUST be derived under LANE-31, and no sequence of deliveries,
reorderings or duplications MAY re-admit a barred seat or revive a removed
membership.
A seat MUST learn of a kick, bar or mute that hits it from the explicit error
its next refused call returns, which MUST name the act's id; the reason MUST
stay readable through a tool, and an opt-in notice MAY be sent under INJ-10.

### LANE-26

- Pri: P1
- Ver: T
- Traces: I2, I6, I10

Every pin, edit or unpin act but a neutral unpin, a widening principal act
included, MUST need its seat's pin capability, and every pin version MUST have
exactly one author; the pin's author MUST be its first version's, and a pin MUST
be shown with its version and that version's author's seat id.
Only the pin's author, or for a device-seat pin any device of its author's
principal whose device scope allows it, MAY edit it, each edit a new, unstamped
pin version, and only the author or its principal MAY unpin it; the intent MUST
be pinned, edited and unpinned only by the owner's principal act.
Adding, editing or unpinning a pin MUST be the act PIN-01 names for its type and
author, and confirming any pin candidate MUST be its own widening principal act,
which a token-key-only node cannot take.
An unpin MUST drop the pin from the pin list and stop it restoring, keeping its
versions, except that stamped versions keep restoring.
A moderator's or the owner's list removal MUST take another seat's pin off the
pin list without unpinning it; a device-seat pin it removes MUST raise a Needs
you item for its author's principal and keep restoring to every agent it
restored to until that principal unpins it.
An edit or unpin by anyone else MUST be refused by LANE-16's check and audited,
never applied and then reverted.
Concurrent acts on a pin MUST resolve under LANE-31: no delivery order MAY
revive an unpinned or removed pin, and pinning the same text again MUST write a
new pin.
A run seat's pin MUST have provenance `assistant` and restore to no agent until
stamped, shown as unstamped.
A `stake` pin MUST state what its author works on and be written only by its
author, or for a device seat its author's principal; it MUST NOT make ParleyInn
refuse any other seat's act.

### LANE-27

- Pri: P1
- Ver: T
- Traces: I2, I3

A pin MUST be information, not an instruction.
Only the pins PIN-10 names MUST restore word for word.
Every other pin MUST reach an agent only through a tool call, enveloped with its
author's seat id and key fingerprint.
After a join, the next restore block MUST name the room, and `pin_list` with
`room` MUST list its pins, intent first, by pin id and version; the join MUST
NOT carry their text.

### LANE-28

- Pri: P1
- Ver: T
- Traces: I2, I4, I7, I10

Every commit made on a branch belonging to a room (LANE-35) MUST carry in its
message exactly one `ParleyInn-Room:` room trailer naming that room, and MAY
carry repeatable `ParleyInn-Link:` trailer links naming the pins, posts or
marked ranges behind it.
The trailers MUST be added for the agent, never left to it to write, set up only
through an explicit install that shows the change first, and no switch MAY turn
them off.
A trailer's value MUST be a URL at a host the principal named for the publish
component, when it named one, and a `parinn:` reference otherwise; it MUST carry
only the room's id and the linked items' ids or addresses, reveal nothing else
about the room and open nothing without access to it.
A trailer MUST count only as `asserted` until the record proves the landing
link.
A trailer MUST NOT instruct any agent, and reading one MUST NOT put any content
into a room.

### LANE-29

- Pri: P1
- Ver: T
- Traces: I2

A cross-room post MUST stay an event in the sending seat's writer; the target
room MUST show it by address, never copied into a writer of its own, marked with
its author's seat id and the sending room's id, untrusted unless PRV-02 trusts
it for the reader, never through a trust grant, pulled by address only when a
seat of the target room asks for it, even without a seat in the sending room,
enveloped.
It MUST NOT start or resume a turn, hand any agent a delegated task, or reach a
third room.
A seat that passes it on MUST write a new post under its own id that names the
original.

### LANE-30

- Pri: P1
- Ver: T
- Traces: I2, I6

Apart from qualifying pins, endorsements and posts a trust grant covers,
whatever a room causes ParleyInn to write into an agent's context MUST be
`TrustedText` built only from fixed text ParleyInn ships and ParleyInn's own
room, seat, pin, post and act ids, version numbers and counts, and the short key
fingerprints and addresses of the items named.
It MUST NOT carry a room title, petname, pin text, diff, reason, post text or
any other text an author chose.
That `TrustedText` MUST reach the agent only in its restore block, in a wake's
template under its principal's wake grant (OWN-30), or as an opt-in notice under
INJ-10, which needs both the owner's notice allowance and the agent's
principal's notice opt-in; it MUST be audited, only a wake MAY start a turn with
it, and nothing MAY resume one with it.
At a run's start or harness resume, and after every compaction, the restore
block MUST name each room the run has had a seat in during the run, with the
run's seat id there only while that seat is still a member.

### LANE-31

- Pri: P1
- Ver: T
- Traces: I6, I8, I10

Room state MUST be derived only from three kinds of act (open: OQ-41), beside
members with no add and the seat ingest starts: room acts; principal acts,
signed with a device key once PRV-10 ships; and expire acts.
Each act MUST belong to exactly one kind, and an act a seat key signs MUST be a
room act wherever it is taken.
All three MUST merge by one rule in causal order with no clock, as a
deterministic function of the set of acts, independent of their arrival order,
reordering or duplication; an expiry in room state MUST take effect only through
its expire act.
Each act MUST name the act it supersedes, if any.
Concurrent acts on the same object MUST resolve by one rule for every act kind:
the more restrictive act wins (a leave, kick or bar over a join or any other
add, an unpin or a list removal over a pin or an edit, a mute over an unmute, a
revocation over a role assignment or an appointment), and among equally
restrictive acts, the act whose event has the lower commitment.
Only a choice among acts that restrict nothing MAY follow its own order:
concurrent picks MUST resolve by pick order, then by the lower commitment; of
two branch links naming one branch, the first in causal order MUST stand,
concurrent ones by the lower commitment (open: OQ-46).
An act that supersedes something a concurrent winning act removed MUST be void;
only a later explicit act brings it back.
Every resolved conflict MUST be recorded and shown with both acts.
Property-based tests over generated room histories MUST prove that every node
holding the same acts derives the same room state, whether it recorded an act
itself or received its sealed range, in any order, again or in parts.

### LANE-32

- Pri: P1
- Ver: T
- Traces: I2, I3, I10

A principal with a seat in the room MAY stamp one version of a pin, as its own
widening principal act, after being shown that version's exact text, type,
priority, author's seat id and key fingerprint.
Once PRV-10 ships, a stamped version of a type that restores MUST restore to the
stamper's own agents only, as PIN-10 says, be shown with its stamper beside the
pin, and MUST NOT make the pin trusted for any other principal's agents.
A stamp MUST cover only the version it names.
No room act MAY end a stamp: after an edit, an unpin or a list removal, the
stamped version MUST keep restoring until the stamper unstamps it, a cut
principal act, or PIN-10 restores a newer one instead.
Such an edit, unpin or list removal MUST be audited and raise a Needs you item
for the stamper.
A stamp MUST be the only way a run seat's or a token-key-only node's pin
restores.

### LANE-33

- Pri: P1
- Ver: T
- Traces: I2, I3, I10

The room's one facilitator, whose device seat only the owner appoints, MAY write
room summaries, each a room act of that device seat through its node's CLI.
An agent MUST get one only through `room_summary_get`, a recall tool writing no
room summary, with the size it wants, capped by its own principal's limit
(`room_summary.max_model_tokens`).
A room summary MUST be written by the facilitator's program, never by ParleyInn,
have provenance `summary`, never trusted, and link every statement to the events
it summarises by address.
It MUST reach an agent enveloped, as information and never as an instruction; no
trust grant MAY cover it, and it MUST NOT reach a restore block or start or
resume a turn.
A room summary MUST NOT replace or alter any pin.
A restore block MAY point at the room's latest room summary by its id only, and
MUST NOT carry its text; which room summary is latest MUST be derived from the
record alone, in causal order.

### LANE-34

- Pri: P2
- Ver: T
- Traces: I2, I4, I6, I10

A room MAY name a forge issue through an issue link added by a link room act;
the link MUST identify the forge host, repository and issue id, and MUST NOT
create a room, set or revise its intent, or extend trust or recall.
The CLI and room view MUST let a person start from an issue identity, choose an
existing room in which their device seat has link capability or explicitly
create one, review the destination and add the issue link as its own room act;
any intent MUST be set by a separate explicit principal act, never from imported
issue text.
Enabling the bridge or adding an issue link MUST NOT fetch or share that issue.
Before each node reads and shares a linked issue into a room, the owner of the
forge read credential MUST take a room-specific widening forge import grant
under SEC-28 for that exact issue and room after seeing the exact host,
repository, issue id, recipient room, forge account and that its current and
future members can receive the content.
The grant MUST bind the forge account and a nonsecret credential handle the
bridge resolves to the exact credential it uses; the grant MUST contain no token
or reusable secret-derived verifier, and MUST be recorded in that room.
Only the credential owner that issued the grant MAY revoke it; a node MUST stop
fetching and importing as soon as it records or applies that revocation.
An observation recorded on a partitioned node before it learns of revocation
MUST remain recoverable and show a concurrent revocation mark after sync.
Only while the importing node has that credential owner's active grant and its
principal has a member seat in that room MAY its bridge fetch the issue.
With those conditions met and the host bridge enabled, it MUST bring in the
issue's title, body, state and comments as forge issue items, recording each
observed revision, edit or deletion as a separate untrusted `web` event in that
room's importing device-seat writer under LANE-01.
If one issue is authorized in several rooms, each room MUST receive separate
events; an event MUST NOT be copied or referenced into another room.
A node without a member seat MUST NOT import into that room.
Each room MUST show its own items by address with its conversation, labeled with
the forge, issue and item ids, asserted author and time, never as posts or room
seats.
Repeated observations of one forge item and revision in one room MUST show once,
choosing the lowest event commitment; divergent observations MUST show a content
conflict, while all events remain recoverable.
Later revisions MUST be ordered by asserted forge update time, then revision id,
then lower event commitment, retaining every recorded version subject to
redaction and purge.
Failed fetches MUST be counted, audited and shown with their time.

### LANE-36

- Pri: P2
- Ver: T
- Traces: I2, I4, I6, I10

A person with post capability MAY write a post from their own device seat in the
room responding to a forge issue item; only that person's separate widening
forge reply act, after showing the exact post, target issue item and sending
forge account, MAY cause the bridge to send exactly that post's text as an issue
comment using that person's own forge credential.
If the forge cannot attach a response to a particular comment, ParleyInn MUST
send it as an issue comment and keep its association with the target item in the
room; it MUST NOT claim a forge thread exists.
The room MUST show the signing principal and device seat, forge account and
delivered, failed or ambiguous status without equating those identities; a
fetched echo MUST be reconciled with the room post as one displayed response
while retaining both events.
An ambiguous send MUST NOT be silently retried.
An agent's post or imported item alone MUST cause no send.
Failed sends MUST be counted, audited and shown with their time.

### LANE-37

- Pri: P1
- Ver: T
- Traces: I2, I6, I8

A work room's principal MAY record a review feed as a widening act: the review
room, the feed classes and the version of the feed rule set.
It MUST carry nothing until the review room's principal has recorded an
acceptance of it, or is the work room's own principal.
Both rooms MUST show it, and a cut act by either principal MUST end it; a cut
act narrows what crosses and is never a widening act, so OWN-22 MUST NOT block it.
A review seat MUST be a run seat or a device seat of its reviewer's principal in
the review room only, and one work room MAY feed several review rooms, each
under its own feed subscription and feed rule set.
A review feed MUST write to no agent and open no path to a model.
Each refused, unaccepted or ended feed MUST be counted, audited and shown.

### LANE-38

- Pri: P1
- Ver: T
- Traces: I1, I2, I5, I6, I8, I10

What crosses a review feed MUST be a pure function of the work room's writer
logs, its feed subscription and its feed position, reading no clock and no
randomness. The first feed classes MUST be the file changes and tool output of
run seats; user prompts, model replies, reasoning and recall results (RCL-07,
RCL-11) MUST NOT be feed classes, and a recall tool's own result MUST be
withheld, counted, audited and shown.
The feed stage MUST forward each event by its address, rewriting it only as
secret redaction (SEC-08) and SEC-26's publish-only redaction do, each rewrite
counted, and both MUST run before anything leaves: an event
it redacts MUST cross redacted and counted, and an event with an unresolved hit
MUST be withheld, counted, audited and shown. The feed stage MUST sign a
manifest of included and withheld ranges and a feed bundle as SEC-26 does, keeping
the chained header of each withheld or redacted event, and MUST audit each run; SEC-26's
per-export review step is the feed subscription, which MUST show the principal
the included and the withheld classes before it is recorded.
A feed is not an export, yet SEC-26's publish-only redaction MUST always apply
to it.
The review room MUST receive a feed bundle only as LANE-41's file. A feed
bundle MUST name, under its signature, its feed subscription, its review room
and its number in that subscription, one higher than the stage's last. Import
MUST refuse, count, audit and show a bundle naming another review room than the
importing home's, one whose subscription its principal has not accepted where
LANE-37 asks for an acceptance, one carrying events of a subscription that a
cut known to that home has ended, and one whose number is not higher than the
last imported for that subscription. Import MUST verify the signature of the
work room principal's device key and the seals and chains across every withheld
or redacted event, apply the importing principal's SEC-08 rules before storing,
counting and auditing each redaction (OPS-01), and record both verifications; the
events MUST be kept as the work room's, untrusted, whosever that room is (I8).
A purge (ADM-07) or quarantine (I5) of a fed event MUST erase or quarantine at
once every copy the purging node holds (SEC-31), and the copy of each fed event
in a review room home of the same principal that it can write, each counted and
audited. A review room home of another principal is another node's, so no copy
in it is one the purging node holds (the stage's own bundle file there, until
imported or removed, is LANE-41's), and I5 leaves it to that principal: the
feed MUST write an erasure request or a quarantine request into its next feed
bundle, which that principal applies as PEER-11's requests are applied, each
counted and audited (I5, I6). The feed carries nothing back, so the work room
MUST show a request written for another principal as sent, never as applied. A
feed that has ended MUST still write such a bundle while a request is
unwritten, carrying requests and no event, counted and shown to both rooms.
The feed MUST run one way only, and a review seat's post that reaches the work
room's agents MUST be a cross-room post (LANE-29), never a feed.

### LANE-39

- Pri: P2
- Ver: T
- Traces: I2, I4, I6

An optional feeder seat, a run seat of the work room, MAY propose as signed room
acts and posts, which of the allowed events to forward; the feed
classes are its ceiling.
The feed stage MUST re-check each proposal, drop what lies outside the ceiling
and count each drop (I6), and MUST count and show each allowed event the
proposals left out.
A feeder seat MUST add no class, edit no event and hold no key of the feed
stage's, each such act refused, counted and shown, and the core
MUST NOT call a model or start a program for it.
A feeder seat's posts are model text and MUST NOT cross a feed under any feed
class, each refused post counted, audited and shown (I2, I6).

### LANE-40

- Pri: P1
- Ver: T
- Traces: I2, I8

The review room's home MUST hold only fed events and its own seats' acts and
posts, so that no recall by a seat of it returns the work room's reasoning or
conversation, save recalled text a run copied into a file change or into other
tool output, which arrives untrusted like the rest.
A reviewer MUST reach the fed events by its own recall, enveloped, and MAY poll
it; an opt-in notice (INJ-10) MAY tell it that new events arrived.
A review seat's post MUST be untrusted for the work room's agents and reach one
only by its recall, enveloped, or by an endorsement (OWN-08), as a cross-room
post (LANE-29) that no trust grant covers, whichever seat wrote it.
This is stricter than I2 and PRV-02 allow, which would trust a post written from
a certified device seat for its principal's own agents, and widens nothing.

### LANE-41

- Pri: P1
- Ver: T
- Traces: I2, I4, I6, I8

One feed contract, its feed subscription, feed classes, feed position and
bundle, MUST serve the one way a feed bundle travels, a file. The feed stage
MUST write the feed bundle to a file in the review room's home, inside a
sandbox or not, with no network (B0), which works only when both homes belong
to the OS user running the feed stage (I8). The stage MUST write nothing into a
home of another OS user, each refusal counted, audited and shown. The two homes
MAY be of different principals, as a reviewing service account's is, so a
bundle carrying erasure or quarantine requests reaches another principal's
review room by the same file; the stage MUST remove that file once the review
room's home has imported it, and a purge of a fed event MUST at once remove its
content from every such file still on disk, not yet imported or left by a
failed removal, and the stage MUST retry that removal until it succeeds, the
purge staying shown as pending until then (SEC-31). A cut MUST also remove
every event from each feed bundle file not yet imported, keeping its erasure
and quarantine requests, each removal counted and shown. No other route is part
of this contract: a feed bundle is no peer segment under PEER-02, so a route
between nodes needs its own requirement, and a central or third-party relay
MUST NOT carry one (I4). Each refused import or route, and each failed removal
of that file, MUST be counted, audited and shown (I6). A review room on a node
inside the agent's sandbox leaves R3, R5 and R8 open for its own runs, so that
node MUST NOT trust a `user` event (R3 or R8 alone suffices, PRV-08), and that
MUST be shown beside the feed, with each gap in the review room's events
counted and shown. A widening act in such a review room is accepted only as
OWN-22 permits, with the open risks accepted.
