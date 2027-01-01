---
id: ADR-2612261501
title: "A revocation names the last event it accepts from each writer"
status: accepted
summary: >-
  ENG-29's record of PRV-10's rule for a revoked key. Nodes could disagree for
  good about its events, because each kept what it already held. The revocation
  now names the last event it accepts from each writer, and events up to there
  stay trusted. Approved by the security reviewer on 1 January 2027.
---
# ADR-2612261501: where a revocation cuts a key

Proposed on 26 December 2026. The stakeholder chose this direction the same
day.

Accepted on 1 January 2027 by Jan-Eric (GitHub `jeduden`), the named security
reviewer ENG-29 asks for. Told that `/consent` on
[pull request 416](https://github.com/jeduden/parleyinn/pull/416) is that
approval, and that OQ-63 stays open, they
[gave it](https://github.com/jeduden/parleyinn/pull/416#issuecomment-8293324117)
to PRV-10's text as the pull request changes it.

## Context

Once a node held a revocation, PRV-10 had it refuse the revoked key's events
that it did not already hold. An event that an earlier seal covered was exempt.
What a node already held depended on what arrived first:

- The laptop gets event 7, then the revocation. It keeps event 7.
- The home server gets the revocation, then event 7. It refuses event 7, each
  time it is sent.

The two never hold the same segments. PEER-03 promises equal room state only to
nodes that do, so theirs can differ for good: a pin restores on one and not on
the other. The rule has a reason. A thief holding the key can write events that
claim to be old, so neither a signed time nor the heads an event cites can
settle it.

## Decision

The stakeholder chose the direction and approved the wording:

1. A revocation names, for each writer whose seat key the revoked key is or
   certified, the last seq it accepts and the chain head there. A writer it does
   not name has no accepted event.
2. Every node counts events up to that line and none past it, whatever arrived
   first. A writer whose chain head at that seq differs is refused.
3. Of the revocations of one key that count, the lowest seq holds for each
   writer, so the result depends only on that set. OQ-63 asks which count when
   one refuses another.
4. An event past the line that a node already holds stays in its record, marked
   and recallable, and stops counting. Nothing is erased (I1).

A writer's retirement already names its last accepted seq (PEER-05).

### Wording for PRV-10

This replaces PRV-10's sentence that starts "Once a node holds a revocation":

> A revocation MUST name, for each writer whose seat key the revoked key is or
> certified, itself or through a token key, the last `seq` it accepts and the
> chain head there; a writer it does not name has no accepted event.
> Every node MUST refuse each event past that `seq`, and every event of a writer
> whose chain head there differs, whatever arrived first.
> Of the revocations of one key that count (open: OQ-63), the lowest `seq` MUST
> hold for each writer, one not naming the writer being lowest.
> An event so refused that the node already held MUST stay in its record,
> untrusted, shown as past the revocation, and count in no derived artifact but
> the search index, which recall reads.
> A key or certificate the revoked key issued MUST count only when an accepted
> event records it.
> A revocation MUST keep the class OWN-11 gives it, and MUST be widening when
> naming a writer's last `seq` removes a pin from a restore block.
> Before it is confirmed, a revocation MUST show which pins and acts this node
> holds that it stops counting.

PRV-10 also trusted a principal act, post or pin only when "the key is not
revoked". That would end trust in everything the key ever signed, wherever the
revocation cuts it, against point 2. Asked "Keep trusting a revoked device's
earlier pins and acts?" on 1 January 2027, the stakeholder chose "Trust up to
the cut". Those words become:

> and no revocation refuses it.

A revocation here is the principal act that replicates. A `revoked` key event
marks the key only in its own node's key event log, and keeps the fields PRV-12
gives it.

PIN-10 and PIN-11 follow: a pin stops restoring once a revocation refuses its
event, and no longer because a certificate it chains through is revoked. SEC-27
and PEER-07 point at PRV-10's rule.

### Costs

- Honest events the revoking node had not received count nowhere. An agent on a
  laptop that was offline loses the effect of its last pins and acts.
- A pin past the line stops restoring on nodes that had it, so a revocation can
  loosen a constraint. The wording makes such a revocation a widening act.
- Whoever may sign a revocation can set the line too low and cut honest
  history. The act therefore shows what it stops counting before it is
  confirmed. Who may sign one does not change, and no later act raises the line.
- A line set too high leaves a thief's events trusted up to it. A later
  revocation that names a lower `seq` cuts them.

## Alternatives

- **Trust nothing a revoked key signed.** PRV-10 keeps "the key is not revoked".
  A line set too high then leaves no pin or act of a thief's trusted, but every
  revocation drops all the pins that device wrote, until they are pinned again.
- **The same, and a later act may accept more.** A widening principal act names
  a range past the line that counts after all. It saves honest events, at the
  risk of accepting a thief's.
- **Keep PRV-10's rule and show the difference.** Each node shows which events
  its peers hold and it refused. Nothing changes in PRV-10, but the principal's
  nodes can go on disagreeing, and an agent's constraints then depend on the
  machine it runs on.

## Consequences

- OQ-63 opens: which revocations count when one refuses another, as when a thief
  and the principal each revoke the other's device, or a device revokes its own
  key. It closes before M7 builds PRV-10.
- OQ-61 closes, and PEER-14's generated histories can require equal room state
  after a revocation too.
- PRV-10 is still built in M7, and must pass its recorded I2 security review
  before it ships.
