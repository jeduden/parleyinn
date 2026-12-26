---
title: "1.3 Invariants"
summary: >-
  The single source of ParleyInn's ten invariants, I1 to I10, which every
  requirement serves; other files include it through mdsmith.
---
# 1.3 Invariants

The invariants are ParleyInn's contract. Every requirement serves at least one
of them. A change that would break an invariant is a design change, not a bug
fix. It requires security review and a new major version.

## I1

**Nothing is lost.** Every event an agent saw or produced remains recoverable by
its stable address, (writer, seq), on every node that holds the log for that
event's writer. This recovery holds across any number of compactions and agent
runs. ParleyInn records every exception so each exception can be looked up. The
only exceptions are:

- secrets removed by redaction before storage or on import;
- data the node's principal explicitly purges, or removes under a retention
  policy that principal or managed policy sets;
- what the node's agents see or produce while the node's principal has turned
  capture off or paused capture, unless ingest later records what those agents
  saw or produced.

## I2

**No automatic path from untrusted content to the model.** Content that
originates outside the trusted sources (tool output, web, MCP servers, files,
the model's replies, and anything another node or principal produced, except the
agent's principal's acts signed by a device key it certified, posts and pins
written from a device seat such a key certified, a pin version that principal
stamped, or what a trust grant of that principal covers) reaches the model only
inside an untrusted-data envelope when the agent explicitly calls a recall tool,
or through one of the closed paths below that a principal act names. The trusted
sources are this node's own `operator` and structural events (hook observations
only as PRV-08 allows), the `harness_meta` events its launcher recorded, and,
while the deployment mode is `interactive` and no run on the node leaves R3 or
R8 open, the `user` events matched to a prompt (PRV-08), and, once PRV-10 ships,
principal acts signed by a device key the agent's principal certified and posts
and pins written from a device seat such a key certified, within that key's
scope, a pin version a principal stamped, for that principal's own agents, and
the posts and pins a trust grant of the agent's principal covers. ParleyInn
writes to an agent only through a closed set of paths. Without a principal act:
restore blocks (INJ-01, INJ-02, INJ-04), built only from qualifying pins,
trusted structural fields and fixed text ParleyInn ships; and opt-in notices
(INJ-10) and the fixed templates of OWN-04 and OWN-07, each built only from
fixed text ParleyInn ships, trusted structural fields and ids. On a principal
act recorded at that time: through the harness's own input, only principal-typed
text, a fixed template that references ids, or a post a principal endorsed
exactly as shown inside the template of OWN-08. Under a delegation grant its
principal recorded (OWN-23), and, for an agent of another principal, an
acceptance grant that agent's principal recorded (OWN-26): a delegated task
inside the fixed template of OWN-24. Once its requirements ship, a principal may
also trust another principal by key for its own agents, in one room or
everywhere; the pins that principal wrote from device seats one of its device
keys certified then restore to those agents, and its posts reach them inside the
fixed template of OWN-29. ParleyInn applies such grants and never grants trust
itself. No other write to an agent exists.

## I3

**Constraints are never summarized.** Every pin that restores is stored verbatim
and restored verbatim after every compaction. When the pin budget is too small,
or ParleyInn cannot tell which run it is restoring pins to, it may leave pins
out. The restore block then names each omitted pin by id and gives their number.

## I4

**Each component stays inside one declared network boundary, and only the core
builds what reaches the model.** No ParleyInn component sends telemetry or
depends on a central or third-party service. Managed policy can disable B1, B2
and B3. The boundaries, then the rules on what reaches the model and what leaves
the machine:

- **B0, the core** (hook handlers, the MCP server, the kernel worker, the CLI,
  the TUI and everything that builds what reaches the model): opens no socket
  and makes no outbound connection.
- **B1, machine:** a component may listen only on loopback or on a local
  endpoint only the same OS user can reach, and connect nowhere else.
- **B2, peer:** a component uses only encrypted, mutually authenticated
  connections to nodes and paired phones the node's principal enrolled by key.
  It stays off until that principal turns it on.
- **B3, public:** a component does only read-only publishing, and outbound
  exchange with hosts the node's principal names. It stays off until that
  principal turns it on.
- **To the model:** the launcher, a B1 component, passes into the harness's
  input only text the core built.
- **Off the machine:** ParleyInn's components send data off the machine in two
  ways only. First, an agent receives recalled content through a tool call, or
  ParleyInn writes to an agent through I2's closed paths, and the harness sends
  both to its model. Second, a B2 or B3 component that the node's principal
  turned on sends data out. Any content that a B2 or B3 component brings in is
  trusted only as I2 allows.

## I5

**Bad data can be quarantined, or purged for good.** Quarantine keeps content
away from agents without deleting it. It can be undone, and the record stays
intact for forensics. Anything in the record, and anything derived from it, can
be quarantined. On the node that records it, a quarantine takes effect
immediately, on every path that carries content to an agent or exports it as
trusted. The one exception is the restore block: a quarantine takes a pin or a
landmark out of it only when it is a widening principal act. A completed purge
erases content for good from the node's store, and names every backup that still
holds it. What was erased and why stays on record, never the content itself. No
node can quarantine or purge content on another node. It can only ask, and the
other node's principal decides.

## I6

**No silent failures.** ParleyInn counts and logs every dropped, rejected,
redacted, timed-out or failed operation, and makes it visible to the node's
principal. One audit entry may stand for many like cases, so that repeats bury
no failure. That entry must name the operation, the rule or cause, the number of
cases, and when the first and the last one happened. ParleyInn must still count
every case.

## I7

**Harness configuration changes only on explicit instruction.** ParleyInn
changes harness configuration only through explicit install and uninstall
operations. It shows each change before making it, and never overrides managed
policy or the harness's managed settings.

## I8

**Isolation follows the principal.** The following rules hold:

- **Home.** All local state is bound to one principal's home with strict
  permissions. ParleyInn refuses to operate on a home that does not belong to
  the OS user running it.
- **Others' content.** Content that another principal or another node wrote is
  attributed to its seat key. It is untrusted, except where I2 trusts it.
  Another principal's content can never by itself make this principal's agents
  trust it, nor extend their recall. Neither can content from another node that
  I2 does not trust.

## I9

**ParleyInn never degrades the agent.** A ParleyInn failure never blocks or
slows the agent beyond defined budgets. ParleyInn fails open, except where
continuing would violate I2, I4, or I8. Failing open excuses no loss: an event
lost to a failure still breaks I1, and ParleyInn counts and shows that failure
under I6.

## I10

**Everything derived is rebuildable.** Every derived artifact is a deterministic
function of the set of writer logs that a node holds and that node's own key
set: the same logs and keys always give the same result. Within one writer's
log, events have a strict order. Across logs, an event comes after another only
if its writer had seen that other event, directly or through another event, when
writing it. Otherwise the two have no order, and where one must be chosen, a
fixed rule chooses. Nothing else may influence the result: no clock, no
randomness, and not the order in which logs or events arrived. Whatever should
count must first be in a writer log or the key set. This rule applies to all
derived artifacts (the search index, landmarks, active pins, quarantine set,
room state, origins, trust levels, run and integrity statuses, queues, evidence
and proof classes, and stats). Rebuilding reproduces the content of every
derived artifact exactly, whatever its storage layout.
