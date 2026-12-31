---
title: "1.3 Invariants"
summary: >-
  The single source of ParleyInn's ten invariants, I1 to I10, which every
  requirement serves; other files include it through mdsmith.
---
# 1.3 Invariants

The invariants are ParleyInn's contract. Every requirement serves at least one
of them. The first sentence of each invariant is its intent, and the rest is
read in its light, yet every rule binds as written. A change that would break an
invariant is a design change, not a bug fix. It requires security review and a
new major version.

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

**Only an agent's principal has authority over it.** Content never gains
authority by being stored, recalled or passed on through ParleyInn. Nothing is
trusted except ParleyInn's own words, the words and recorded acts of the agent's
principal, on any of its nodes, and what that principal chose to trust: another
principal, or a text it approved exactly as shown. Trust in another principal
covers that principal's own words, never those of its agents, and is never
passed on. The agent's principal limits any trust it gives and can end it at any
time, for earlier content too. ParleyInn never grants, guesses or widens trust.
Whatever it cannot verifiably tie to a trusted source is untrusted.

Trusted content may reach an agent unasked. Untrusted content is only
information. It reaches an agent only because the agent asked, or because its
principal set up that exchange, such as letting one agent hand tasks to another.
It is marked as untrusted, names who recorded it, and cannot remove or imitate
that mark. A task handed over stays untrusted, and while acting on it the
receiving agent has no more freedom than the one that handed it over.
ParleyInn's own words to an agent are only fixed text it ships and facts about
its record: ids, counts, and names reduced to safe characters. ParleyInn writes
to an agent only through a closed set of paths, each listed in the requirements,
and no other write exists.

## I3

**Constraints are never summarized.** Every pin that restores is stored verbatim
and restored verbatim after every compaction. When the pin budget is too small,
or ParleyInn cannot tell which run it is restoring pins to, it may leave pins
out. The restore block then names each omitted pin by id and gives their number.

## I4

**ParleyInn's own components send data off the machine only where the principal
turned them on.** What an agent reads still goes to its model through the
harness. Each component stays inside one declared network boundary, and only the
core builds what reaches the model. No ParleyInn component sends telemetry or
depends on a central or third-party service. Managed policy can disable B1, B2
and B3. The boundaries, then the rules on what reaches the model and what leaves
the machine:

- **B0, the core** (hook handlers, the MCP server, the kernel worker, the CLI,
  the TUI and everything that builds what reaches the model): opens no socket
  and makes no outbound connection.
- **B1, machine:** a component may listen only on loopback, where it demands a
  secret, or on a local endpoint only the same OS user can reach, and connect
  nowhere else.
- **B2, peer:** a component uses only encrypted, mutually authenticated
  connections to nodes and paired phones the node's principal enrolled by key.
  It stays off until that principal turns it on.
- **B3, public:** a component publishes read-only, and exchanges data, outbound
  only, with hosts the node's principal names. It stays off until that principal
  turns it on.
- **To the model:** the launcher, a B1 component, passes into the harness's
  input only text the core built.
- **Off the machine:** ParleyInn's components send data off the machine in two
  ways only. First, an agent receives recalled content through a tool call, or
  ParleyInn writes to an agent through the closed paths, and the harness sends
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

**Each principal keeps its own home and its own trust.** The following rules
hold:

- **Home.** All local state is bound to one principal's home with strict
  permissions. ParleyInn refuses to operate on a home that does not belong to
  the OS user running it.
- **Others' content.** Content that another principal or another node wrote is
  attributed to its seat key. It is untrusted, except where I2 trusts it.
  Another principal's content can never by itself make this principal's agents
  trust it, nor extend their recall. Nor can untrusted content from any other
  node.

## I9

**ParleyInn never degrades the agent.** A ParleyInn failure never blocks or
slows the agent beyond defined budgets. ParleyInn fails open, except where
continuing would violate I2, I4, or I8. Failing open excuses no loss: an event
lost to a failure still breaks I1, and ParleyInn counts and shows that failure
under I6.

## I10

**The record and the node's keys decide, and everything else can be rebuilt from
them.** Every derived artifact is a deterministic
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
