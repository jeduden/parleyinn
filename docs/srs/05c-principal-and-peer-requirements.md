---
title: "5. Functional requirements: principal acts"
summary: >-
  Normative functional requirements for principal acts (OWN): answers
  to held requests, run controls, endorsement, the principal-act classes
  and the sandbox state they rest on. Part of §5; the peer network
  continues in 05d.
---
# 5. Functional requirements: principal acts

## 5.13 Principal acts (OWN)

The security reviewer reviews the OWN requirements together.

### OWN-01

- Pri: P1
- Ver: T
- Traces: I2

Each agent's run MUST have exactly one principal, the principal of the node that
records it.
Only principal acts of that principal, signed by a device key it certified once
PRV-10 ships, MAY instruct it.
Another principal's text MAY reach it only as recalled content inside the
envelope, as a post its principal endorsed (OWN-08), as a pin version its
principal stamped (LANE-32), as a delegated task under an acceptance grant its
principal recorded (OWN-26), or as the posts and pins a trust grant of its
principal covers (OWN-29).

### OWN-02

- Pri: P1
- Ver: T
- Traces: I2, I6

A principal act MUST be recorded as an `operator` event in the writer of the
principal's device seat for the device that signs it (before PRV-10 ships, this
node's own device seat), in the room it acts on, which that node first joins
without admission when its principal has a member seat there (LANE-23), or in
its personal room, naming the room, when it acts on no room or on a room its
principal has no member seat in or a paired phone signs it, and that room shows
it by address as it shows a cross-room post (LANE-29); either way covered by
that writer's seal (REC-18), marked with its principal surface, which before
PRV-10 ships tells it from a room act, and, once PRV-10 ships, signed by that
device's device key, only when written at an authenticated principal surface:
the browser room view under SEC-20, the CLI or TUI at a terminal under OWN-12,
or a paired phone within its scope (OWN-17), which seals its device seat's
writer while the node it pairs with holds it (open: OQ-39), each within OWN-11's
class rules.
Input typed into the harness, at its own prompt or in the terminal the launcher
hosts (terminal takeover), is the harness's own channel, which the launcher
never carries: ParleyInn MUST record it as a `user` event or as a `harness_meta`
event recording only that input arrived and MUST NOT treat it as a principal
act.
ParleyInn defines no slash commands; a harness skill that calls an MCP tool or
the CLI makes the agent's own tool call, never a principal act.
An act a seat key signs is a room act under LANE-31 wherever it is taken, never
a principal act.
Every principal act the [domain model](../domain-model/index.md) lists MUST pass
this rule at every principal surface.
An act from anywhere else MUST be refused and audited.

### OWN-03

- Pri: P1
- Ver: T, I
- Traces: I2

A principal's steers, replies, hand-back notes and endorsements MUST reach an
agent only through the harness's own input interface (the Agent SDK, ACP, the
Codex app-server, or the terminal the launcher hosts), never through ParleyInn
hook output.
The text MUST be principal-typed text or a fixed template its requirement names,
and MUST NOT embed any field of an untrusted event, except the endorsed text of
OWN-08, the delegated task of OWN-24 and the post text OWN-29 allows.

### OWN-04

- Pri: P1
- Ver: T, I
- Traces: I2

Hook output MAY carry a permission decision (allow, ask, deny, defer) that
ParleyInn computed from the rule levels (OWN-10) and permission grants the
principal signed, with a reason drawn from a fixed template set that references
ids, built as `TrustedText` (INJ-03).
It MUST NOT carry principal-typed text or any field of the record.

### OWN-05

- Pri: P1
- Ver: T
- Traces: I6, I10

Every permission request, question and hand-off MUST be recorded as a held
request with a stable id, bound to the harness's own id for it where one exists.
Any principal surface MUST be able to answer it.
The first valid answer in causal order MUST win; later answers MUST be recorded
as superseded.
Concurrent conflicting answers MUST resolve to deny, and the conflict MUST be
recorded and shown.

### OWN-06

- Pri: P1
- Ver: T
- Traces: I9, I6

ParleyInn MUST NOT deny a held request when its hold window ends unless the
agent's principal turned on an away policy (OWN-07).
ParleyInn MUST keep a held request waiting, within its hold window, only while
managed policy permits it and a principal surface that can answer it is
connected (the browser room view or a paired phone with a live connection), or
while the harness's own prompt stays answerable; otherwise it MUST only mirror
the held request.
While a held request waits, the harness's own prompt MUST stay answerable;
ParleyInn MUST keep it waiting only through a harness adapter that keeps the
prompt so (ASM-18), and MUST otherwise mirror the held request and leave the
answer to the harness.
If ParleyInn fails while a held request waits, the harness MUST fall back to its
own prompt; a failed wait MUST NOT allow the action.

### OWN-07

- Pri: P1
- Ver: T
- Traces: I2, I9

A principal MAY turn on an away policy per room or as the principal's default,
recorded as a principal act, never by a settings key, and turned off as a cut
one: keep going (at the hold window the agent stops waiting, the harness gets a
deny with the fixed text "Held for your principal as `<id>`; continue with other
tasks", and the held request stays open for the principal), pause at the first
ask, or stop at the first ask.
An away policy MUST act only as the answer to the agent's own pending held
request and MUST NOT start or resume a turn.
A later allow of such a held request MUST reach the agent only as the fixed
template "Held request `<id>` was allowed by your principal" through OWN-03,
together with a permission grant that lets the identical action pass.
The template MUST go only to the run that made the held request, and every
held-request id shown to an agent MUST resolve through `event_get` to the held
request's recorded event (RCL-08).
Where the harness offers no input interface, that template MUST be returned as
`TrustedText` on the agent's next `UserPromptSubmit` or `SessionStart`, or its
absence MUST be listed under OWN-15.

### OWN-08

- Pri: P2
- Ver: T
- Traces: I2, I6

Any principal with a seat in the room MAY endorse a post to one of its own
agents.
Endorse MUST send exactly the text shown at confirmation, after any edit the
principal made, with invisible characters stripped and their count recorded; a
post longer than its preview MUST be expanded before Endorse enables.
The endorsement MUST be a principal act under OWN-11, signed by the principal's
device key, naming the post's commitment and its author's seat key, the target
agent, the original text and the exact text sent; an edit MUST be shown to the
post's author as a diff.
It MUST reach the agent through OWN-03 inside a fixed template that names the
author's seat key's short fingerprint and the post's address around the endorsed
text.
No agent-facing path MAY carry a petname.
A principal's own device-seat posts MUST reach its agents only by recall or this
endorsement.
No role, membership or room setting MAY make another principal's posts trusted
for an agent; only a trust grant the agent's own principal records under OWN-29
MAY do so.

### OWN-09

- Pri: P1
- Ver: T
- Traces: I2

Beside what it returns to a tool call, ParleyInn MUST write to an agent only
through the closed paths this requirement lists; no other write to an agent
exists.
With no principal act for each write, they are: restore blocks (INJ-01, INJ-02,
INJ-04), built only from qualifying pins, trusted structural fields and fixed
text ParleyInn ships; opt-in notices (INJ-10) and the fixed templates of OWN-04
and OWN-07, each built only from fixed text ParleyInn ships, trusted structural
fields and ids; a delegated task inside the fixed template of OWN-24, under a
delegation grant in force (OWN-23) and, for an agent of another principal, an
acceptance grant that agent's principal recorded (OWN-26); and, under a trust
grant in force, the pins it covers, restored, and the posts it covers, inside
the fixed template of OWN-29; and, under a wake grant in force, the fixed
template of OWN-30, naming each waiting post no trust grant covers only by its
address and its author's short key fingerprint.
On a principal act recorded at that time, they are, through the harness's own
input: only principal-typed text, a fixed template that references ids, or a
post the agent's principal endorsed, exactly as shown at confirmation, inside
the template of OWN-08.
ParleyInn MUST NOT start or resume an agent or a turn except on a principal act
recorded at that time, through a delegation under a delegation grant in force,
or by a wake under a wake grant in force (OWN-30).
Any other post, an agent's included, an opt-in notice, a model reply or a
watchdog observation MUST NOT start or resume a turn.

### OWN-10

- Pri: P1
- Ver: T
- Traces: I2, I7

Each action class (shell prefixes, writes outside the worktree, package
installs, pushes, force pushes, protected branches, network fetches, deletes, CI
and harness-configuration edits, secrets, landing) MUST have one rule level: act
without asking, act when told, ask first or hand off.
A repository configuration MUST only tighten levels.
A recall-tainted run (SEC-13) MUST have the action classes SEC-13 configures as
sensitive tightened one level.
A delegate (OWN-24), a subagent included, MUST NOT have a looser level than its
delegating agent.
Every rule level change the principal makes MUST be a principal act.

### OWN-11

- Pri: P1
- Ver: T
- Traces: I2, I8

Every principal act MUST belong to exactly one class, as the [domain
model](../domain-model/acts-and-roles.md) lists them: cut, neutral or widening.
Among them, declining a join request, revoking a role assignment, revoking a CI
key, stopping publishing a room, ending a review feed, revoking a service
account's certificate, tightening a rule level, turning capture on, and turning
off a B1–B3 component or a bridge are cut; acknowledging counters and
dismissing a Q3 or Q4 item other than a directed post are neutral; and OWN-12's
widening pin acts, asking for a device seat's join to a room its principal has
no member seat in, setting a room setting, changing a retention policy,
publishing, accepting configuration, enrolling a CI key, rotating a device key,
certifying a service account's principal key, turning on or changing an away
policy other than turning it off, loosening a rule level, and answering a
hand-off (OWN-20) are widening.
A principal act no requirement names is widening.
Any principal act that removes a pin from a restore block or stops this node
recording its own runs' events MUST be widening whatever verb carries it, except
an unstamp or a trust-grant revocation, which withdraws only the acting
principal's own trust (LANE-32, OWN-29).
Room acts and expire acts (LANE-31) are not principal acts and carry no class.
A widening act MUST be accepted only from an authenticated principal surface
(OWN-02) and only while OWN-22 permits it: every run on the node blocks the
residual risks, or the principal's risk acceptance covers those left open; the
acceptance itself is exempt from that condition and is made only at the
controlling terminal under OWN-22.
Where the principal or managed policy requires an authenticator, every widening
act MUST also carry its own presence proof, bound to the digest of the act's
canonical encoding and to the room view's exact origin, port included; the first
authenticator MUST then be enrolled only with attestation that chains to a trust
root shipped with ParleyInn, which the person cannot change, and only if the
authenticator is certified to enforce user verification on the device, or
through a managed-policy entry belonging to root naming the authenticator, and
enrolling another or revoking one is itself widening.
A cut or neutral act MUST be recorded with a mark naming its principal surface,
and any free text in it MUST be recalled as untrusted whatever its event's trust
level.
A harness skill's call to an MCP tool or the CLI is the agent's own tool call
and MUST NOT be accepted as a principal act.

### OWN-12

- Pri: P1
- Ver: T
- Traces: I2

Every CLI verb that writes a principal act (§9.5) MUST refuse unless its
standard input and output are a terminal.
Cut and neutral acts MUST need nothing more.
A widening act MUST also pass OWN-11: while OWN-22 permits it, the terminal
suffices; where an authenticator is required, the verb MUST raise its presence
proof in the browser room view, print that it waits there, and wait rather than
fail.
A refused widening act MUST name the open residual risks and the runs that leave
them open.
A stopped room-view component or launcher MUST NOT lower the confirmation an act
needs.
Read-only verbs need no confirmation, but one whose output is not a terminal is
a recall tool: it MUST envelope record content, record a recall event (RCL-07)
and taint the calling run under SEC-13. `parinn pin add`, `parinn pin edit` and
`parinn pin unpin` write widening principal acts of the pin's author's
principal, each still needing its seat's pin capability (LANE-26), when the pin
is of a type that restores written from a device seat a device key certified
(before PRV-10 ships, this node's own device seat; PIN-10), and room acts on any
other pin, a token-key-only node's included, except that `parinn pin unpin` on a
verdict or on a pin its own agent's run seat wrote writes a neutral principal
act; `parinn pin unstamp` writes a cut principal act (LANE-32); a run seat's pin
is otherwise changed only by room acts, which change no restore block.
A CLI verb that writes a room act, such as `parinn room mute`, MUST sign it with
the seat key of the principal's device seat in that room, give it no OWN-11
class, name the room it acted in, and, as a verb writing a principal act does,
refuse unless its standard input and output are a terminal, except for the
facilitator's program (SEC-32); an agent's tool call MUST act only from its run
seat.

### OWN-13

- Pri: P1
- Ver: T
- Traces: I2

A steer MUST name the turn it was written for.
A steer that arrives after that turn ended MUST NOT be applied to another turn
without the principal's confirmation, a widening principal act.

### OWN-14

- Pri: P1
- Ver: T
- Traces: I6

Before a stop, the room view MUST list the completed effects the record can
show, what is in flight and what is waiting, with whether and how each can be
undone.
No surface MUST show a run as stopped, paused or interrupted until the harness's
acknowledgement is recorded.

### OWN-15

- Pri: P1
- Ver: T, D
- Traces: I6, I7

A control a harness adapter cannot honour MUST be shown as unavailable with its
reason and the launch path that offers it, and MUST NOT be simulated.
`parinn install` MUST offer, as a shown diff, an opt-in that routes every launch
of a harness through the launcher (`parinn launch -- <harness>`) with no
per-launch command. `parinn install` and the message the plugin shows when first
started MUST state what the installed path lacks; for plain-hook Claude Code, at
least the run controls mid-turn steer, interrupt and stop, terminal takeover,
and answering held requests from another principal surface whenever spike S9
(ASM-18) removes it.

### OWN-16

- Pri: P1
- Ver: T
- Traces: I2, I8

The origin secret that authenticates the browser room view (SEC-20) MUST carry a
scope, which the room-view component enforces on the server, as the peer
component does a paired phone's.
A paired phone's device key, whose scope permits only reading, allowing once and
denying held permission requests, never the harness's `allow-session`, MUST be
certified only by enrolling the device, a widening act, and, where an
authenticator is required, each allow from the phone MUST carry the phone's own
presence proof bound to that answer; without the peer component, a browser on
the principal's phone reaches the room view only as a principal surface through
a tunnel the principal runs, not as a paired phone, with a phone-scoped
room-view secret (open: OQ-39), whose issue (`parinn ui --phone`) MUST be a
widening principal act at a terminal (OWN-12), and MUST see the same origin,
port included.

### OWN-17

- Pri: P2
- Ver: T
- Traces: I2, I8

A principal act written on another of the principal's nodes or devices MUST take
effect here only under PRV-10, and only for kinds of principal act, post and pin
within its device scope and up to its maximum rule level.
A paired phone MUST be limited to reading and to allowing or denying held
permission requests and never joins a room: its acts go to its device seat in
the personal room, naming the room, which shows them by address.
It signs with its own device key and seals its device seat's writer with that
seat's key, and the node it pairs with only holds the writer (open: OQ-39).

### OWN-18

- Pri: P1
- Ver: T
- Traces: I2

A command taken from an untrusted event MUST NOT reach any terminal, and the
launcher MUST NOT run it, unless the person first sees its exact text with
invisible characters shown, confirms it (`parinn witness-check start`), and the
act is recorded as their widening principal act.
What reaches an agent stays under I2 and OWN-03, with only OWN-08's, OWN-24's
and OWN-29's exceptions.
A witness check MUST run only through the launcher
(`parinn witness-check start`), outside any agent context, on a fresh checkout
of the exact commit, by a node whose git identity authored no commit on the
branch since it left its base (LANE-05), with network, local endpoints, the OS
user's home directory (`HOME`), the principal's home (its platform key store
entries included, SEC-10) and every write outside that checkout (the
repository's git directory and its other worktrees included) denied, and MUST
record its command by commitment, exit status and tree hash as a `structural`
event.
Unless the platform can deny all of them, ParleyInn MUST refuse the witness
check before confirmation and say which it cannot deny.

### OWN-19

- Pri: P1
- Ver: T
- Traces: I1, I4

Terminal hosting and takeover MUST live only in the launcher, on the machine
where the harness runs.
Terminal takeover is the harness's own channel, never a principal act (OWN-02):
its keystrokes are the harness's own input from the terminal the launcher hosts,
which the launcher MUST NOT carry, and come only from that terminal, never over
its listener (I4).
Input typed at a no-echo prompt during a takeover MUST NOT be stored.
Takeover from another machine MUST NOT exist.

### OWN-20

- Pri: P1
- Ver: T
- Traces: I2

A hand-off MUST raise a Needs you item with the agent's stated reason marked
untrusted.
Hand-back MUST record a worktree checkpoint (REC-20) and send the agent only the
principal's note and the worktree checkpoint's address through OWN-03; the
worktree checkpoint's content stays untrusted.

### OWN-21

- Pri: P1
- Ver: T
- Traces: I6, I10

A room's status (§9.7.2) is computed where shown from room state, the heads,
landings and check states of its branches, its runs' statuses and their
freshness marks, never recorded, and no act sets it directly.
A room MUST show Ready for review only after a principal act marking it ready
(`parinn room ready`) by its owner or a principal whose device seat there is a
moderator, recorded with the branch heads it named.
A later change to any of those branch heads MUST return it to Running or Quiet
until marked again.
A room MUST show Abandoned only after its owner's principal act marking it
abandoned.

### OWN-22

- Pri: P1
- Ver: T
- Traces: I2, I6, I9, I10

A run MAY carry a sandbox state: a `harness_meta` event the core of a node
outside the sandbox records and signs with its sandbox signer key. That key MUST
be readable by no process of the OS user but that core; where the platform gives
none, no risk MUST count as blocked. Every run MUST leave R3 and R8 open until
OQ-40's open part closes; after that, a state counts them as blocked as set out
below. The state MUST name the sandbox instance and which residual risks of §6.1
the sandbox blocks, over a unit measurement or a sandbox claim, either of which
a certified device key MUST have endorsed (PRV-10). A state is shown beside a
run and MUST NOT be trusted as the launcher's `harness_meta` is (PRV-02). The
launcher and an adapter only hand that core input. A run with no such state MUST
count as unsandboxed, be counted and still be recorded. A residual risk MUST
count as blocked for a run only on the node whose core signed the state, for
runs that node records, and only once PRV-10 ships; before it the state MUST be
shown as provisioned, unendorsed and block nothing. R6 MUST never count as
blocked. A state MUST cover a run only between consecutive renewal marks k and
k + 1, one written at each renewal, so that no clock is read; the covering
state MUST be found by an indexed lookup of O(log n), with a rebuild no worse
than O(n log n).
Of states covering one event, the highest serial counts, whatever order they
arrived in, and two states with one serial are a conflict that neither wins. A
node inside a sandbox instance cannot tell it is inside and MUST behave as an
unsandboxed node. A missing, unverifiable, superseded or conflicting state, a
change of sandbox setup a launcher or adapter reports and the span between
renewal marks that ends unrenewed MUST be counted, logged and shown. While any
run on the node leaves a residual risk open, widening principal acts MUST be
refused unless the node's principal has accepted those open risks in a recorded
principal act that names each one, made at the controlling terminal through
`parinn install`, Setup in the TUI or `parinn risk-acceptance record`. The risk
acceptance MUST be shown on every surface beside each run that relies on it,
MUST be asked again when the set of open risks grows, and MAY be withdrawn as a
cut act. Managed policy MAY forbid risk acceptance, so that only sandboxed runs
permit widening acts. An unsandboxed agent can forge the risk acceptance itself;
the risk acceptance names that risk too.

### OWN-23

- Pri: P1
- Ver: T
- Traces: I2, I6

An agent MAY delegate a task to another agent.
A subagent the harness starts for the agent MAY receive a delegated task without
a delegation grant, under OWN-24.
Delegation to any other agent MUST rest on a delegation grant its principal
recorded as a widening principal act, naming which agents may delegate, to which
targets (a new run in a worktree or on an ephemeral node the grant names, or an
existing agent of the same principal), the maximum rule level per action class,
the maximum concurrent delegates and depth, a delegation budget, and an expiry.
That expiry MUST take effect by an expire act the node of the principal that
recorded the grant records, and the delegating node MUST refuse a delegation
past it at use time; before PRV-10 ships, only that refusal applies.
Without a delegation grant in force, a delegation MUST be refused, audited and
shown.
A new delegate run MUST be started by the launcher, through the harness
adapter's run part (SEC-29), never by the core.

### OWN-24

- Pri: P1
- Ver: T
- Traces: I2

Every delegation, a subagent's included, MUST be recorded on both sides with its
delegating agent, its delegation grant when one applies, and the delegated
task's address, and its delegate report on the delegating side (RCL-05).
A delegate MUST have no rule level looser than both the grant's and the
delegating agent's, and MUST fall under OWN-10 and SEC-13 as a delegate.
A delegation to anything but a subagent MUST reach the delegate only through the
harness's own input interface (OWN-03), inside a fixed template that names the
delegating agent, the delegation grant and the delegated task's address, with
the delegated task marked as written by the delegating agent.
A delegate MUST NOT delegate further beyond the grant's depth.

### OWN-25

- Pri: P1
- Ver: T
- Traces: I2, I6

A delegate report other than a subagent's MUST reach a delegating agent only
through a tool call it makes (`delegation_get`), inside the envelope, never
pushed into its context; an opt-in notice that a delegate report waits MAY
appear under INJ-10's rules.
A subagent's delegate report keeps its `subagent_result` provenance, untrusted
(PRV-02), and carries the subagent's recall taint (SEC-13).
Cancelling a delegation, or ending a delegation grant or an acceptance grant,
MUST be a cut act that stops every delegate it covers.

### OWN-26

- Pri: P2
- Ver: T, I
- Traces: I2, I8

Delegation MAY reach an agent on another of the principal's nodes only under
PRV-10, within the device scope, and MAY reach another principal's agent only
under the delegating principal's delegation grant (OWN-23) and when that
principal recorded an acceptance grant naming the delegating principal, the
targets, the maximum rule level, the delegation budget and the expiry, as a
widening principal act on its own node.
The acceptance grant's expiry MUST take effect as a delegation grant's does
(OWN-23): by an expire act the node of the principal that recorded it records,
and by the delegating node refusing a delegation past it at use time, the only
effect before PRV-10 ships.
A delegate on another node takes recall taint as SEC-13 says.
The delegate MUST keep its own principal (OWN-01), and the delegated task MUST
arrive in OWN-24's template marked as from the other principal's agent; how the
delegated task and its delegate report travel between the two principals' nodes
is open (OQ-14).
This requirement MUST pass a recorded I2 security review before it ships
(ENG-29).

### OWN-27

- Pri: P1
- Ver: T
- Traces: I2, I10

Only a person records a verdict; only a principal key never certified counts as
a person's; a revoked service account stays a service account.
The room records no verdict of its own (VIEW-22).
Any person whose device seat in the room has the pin capability MAY record a
verdict on each criterion of the room's intent, and on nothing else: `met`,
`not met` or `needs changes`, as a `verdict` pin, recorded as a neutral
principal act (`parinn verdict record`), as unpinning one is (OWN-11), never
taken by a list removal (LANE-16), and bound to, and recorded with, the intent
version, the heads of every branch the room names on the recording node, and the
addresses of the results and evidence shown at that time.
A verdict MUST NOT be edited; that person's newer one on the same criterion
supersedes it.
ParleyInn MUST NOT derive, suggest or pre-fill a verdict, and an agent's
statement that a criterion is met MUST stay a `claim` (VIEW-06).
A verdict MUST be shown stale once any branch head, the intent version or the
evidence it was bound to changes, and never because the room names a branch it
does not list.
A verdict MUST NOT approve anything for landing; approval and landing stay with
git and the forge (LANE-08).

### OWN-28

- Pri: P1
- Ver: T
- Traces: I1, I2

After a verdict, the person who recorded it MUST be able to course-correct from
the same place, each correction a principal act naming the verdict it answers:
send a correction (`parinn correction send`), principal-typed text that reaches
the chosen agents of that person only through OWN-03, in a fixed template naming
the verdict, the criteria and the result addresses it concerns; where that
person is the owner, revise the intent (LANE-20), recording a new version of the
room's intent pin, which reaches the owner's agents in the room in the same
template and, as a pin, in their next restore block; or retry from a worktree
checkpoint (`parinn correction send --worktree-checkpoint`), starting a new run
through the launcher in a new worktree at a recorded worktree checkpoint, the
retry being its principal's ask for that run's join to the room (LANE-23), given
the intent pin in force through its restore block (INJ-02) and the correction,
and no content of the earlier run except what the new run recalls.
The earlier run and its branch MUST stay on record and be shown beside the
retry.
The criteria a correction names MUST read `no verdict` again until the next
verdict.

### OWN-29

- Pri: P1
- Ver: T
- Traces: I2, I6, I8

A principal MAY trust another principal for its own agents, in one room or in
every room, by that principal's key (`parinn trust-grant record`).
The trust grant MUST be the granting principal's widening principal act,
recorded, revocable at any time as a cut act, and shown in every room it covers
with its grantor, the principal key it names, and its scope.
A trust grant MUST name a principal key and covers only the posts and pins that
principal wrote from device seats a device key of that principal certified,
within that key's device scope (PRV-10); granting a facilitator MUST first show
the grantor that the facilitator reads untrusted room text (T27).
It covers a seat only through a chain of device and seat certificates to that
key, never through a token certificate or another principal key, so it MUST NOT
cover a service account that principal certified.
It MUST NOT cover a run seat, a token-key-only node's device seat, a room
summary or a cross-room post shown in another room (LANE-29), and no trust grant
MAY make an agent's post trusted, since agents read untrusted content.
A trust grant MUST cover nothing in a foreign room, whose items recall marks
untrusted whatever trust grant covers their keys (RCL-10), but the pins PIN-10
keeps restoring there after a leave, kick or bar.
It MUST NOT name a service account its certificate or managed-policy listing
marks as relaying text others wrote, such as one fed by a forge bridge, a CI
bridge or an automation pipeline, a listing without the mark counting as
relaying, and a recorded trust grant MUST cover nothing once the node's key set
holds such a certificate or listing for the principal key it names, whatever
order they arrived in, and no revocation of such a certificate or removal of
such a listing MAY lift that; a revocation of any certificate of the principal
key a recorded trust grant names, or a removal of any listing of it, MUST make
that grant cover nothing unless the grant causally follows it; naming any other
service account MUST show a warning.
While a trust grant stands, the posts of the principal it names, written in its
scope, MUST be trusted for the grantor's agents as the grantor's own posts are
and MUST reach only those whose run has a seat in the post's room, through the
harness's own input interface (OWN-03) inside a fixed template naming that
principal's key fingerprint and each post's address, and its pins written in its
scope MUST restore to them as the grantor's own pins would outside a foreign
room (PIN-10); neither MAY reach any other principal's agents, and no trust grant
MAY start or resume a turn, though a wake under a wake grant MAY carry such a
post (OWN-30).
This push carries only posts a trust grant covers; the grantor's own posts reach
its agents only by recall or endorsement (OWN-08).
ParleyInn MUST apply only trust grants a principal recorded and MUST NOT grant
trust itself: no role, membership, presence hint or room setting MAY make
another principal trusted.

### OWN-30

- Pri: P1
- Ver: T
- Traces: I2, I5, I6, I10

A principal MAY let posts wake its agents' Idle runs (§9.7.1) by a wake grant
(`parinn wake-grant record`), a widening principal act naming one room or every
room, a wake limit, and whose posts may wake: a principal's, by its principal
key, that principal's agents', or its own agents'.
With no wake grant in force, no post MAY wake a run, and managed policy MAY
forbid wake grants. Ending one MUST be a cut act.
A wake grant gives no trust, and a trust grant allows no wake. A post's
author MUST be tied to the principal key named through its seat's certificates,
as in OWN-29, never through the post's text or a name.
A wake MUST start a turn only in an Idle run the grantor's node records, with no
held request open and a seat in the post's room; it MUST NOT start a run,
harness-resume one or reach a run with any other status.
An agent's post MUST wake only the agent it is directed to. A dismissed,
quarantined or cross-room post, a room summary, a pin and a post in a foreign
room MUST wake none.
One wake MUST carry every waiting post that may cause one: a post a trust grant
covers in OWN-29's template, any other only by its address and its author's
short key fingerprint, in a fixed template ParleyInn ships. The agent reads the
text by recall, enveloped. A node that lets an untrusted post wake a run MUST
maintain recall taint (SEC-13), which the run MUST carry from that turn's start.
No post MAY wake one run twice.
A wake is no principal act and instructs nothing (OWN-01): it MUST NOT loosen a
rule level, count as telling the agent to act (OWN-10) or answer a held request.
A post MUST NOT wake a run already woken as often as its wake grant's limit, 10
unless the grantor chose another, the lowest where several cover the post, since
the run's last user turn or principal act on it. All the run's wakes count
together, and no wake or its turn resets the count. At the limit, a Needs you
item MUST say that posts wait.
Each wake MUST be recorded before its turn starts, as that turn's trigger
(LANE-14), naming the run, each wake grant and each post's address; a post
quarantined, dismissed or left without its wake grant by a cut act recorded
before then MUST drop out, a wake left with no post MUST stop, and each post
dropped and wake refused, stopped or failed MUST be audited and counted.
Where a harness adapter cannot start a turn in an Idle run, OWN-15 applies.
