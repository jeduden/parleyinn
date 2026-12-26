---
id: ADR-2612261501
title: "A revocation names the last event it accepts from each writer"
status: proposed
summary: >-
  Under PRV-10, two nodes can disagree for good about a revoked key's
  events, because each keeps what it already held. Proposes that the
  revocation names where each writer ends. Not decided: it needs the
  stakeholder's ruling and PRV-10's I2 security review (OQ-61).
---
# ADR-2612261501: where a revocation cuts a key

Proposed on 26 December 2026. PRV-10 keeps its text until the stakeholder rules
and a named security reviewer approves (ENG-29).

## Context

Once a node holds a revocation, PRV-10 has it refuse the revoked key's events
that it did not already hold. An event that an earlier seal covers is exempt.
What a node already held depends on what arrived first:

- The laptop gets event 7, then the revocation. It keeps event 7.
- The home server gets the revocation, then event 7. It refuses event 7, each
  time it is sent.

The two never hold the same segments. PEER-03 promises equal room state only to
nodes that do, so theirs can differ for good: a pin restores on one and not on
the other. The rule has a reason. A thief holding the key can write events that
claim to be old, so neither a signed time nor the heads an event cites can
settle it.

## Decision

Proposed, not decided:

1. A revocation names, for each writer whose seat key the revoked key is or
   certified, the last seq it accepts and the chain head there. A writer it does
   not name has no accepted event.
2. Every node counts events up to that line and none past it, whatever arrived
   first. A writer whose chain head at that seq differs is refused.
3. Of several revocations of one key, the lowest seq counts for each writer, so
   the result depends only on the set of revocations.
4. An event past the line that a node already holds stays in its record, marked
   and recallable, and stops counting. Nothing is erased (I1).

A writer's retirement already names its last accepted seq (PEER-05).

### Costs

- Honest events the revoking node had not received count nowhere. An agent on a
  laptop that was offline loses the effect of its last pins and acts.
- A pin past the line stops restoring on nodes that had it, so a revocation can
  loosen a constraint. PRV-10 would have to class it, as OWN-11 does.
- Whoever may sign a revocation can set the line too low and cut honest
  history. The review must say who may, and whether the act shows what it cuts
  before it is confirmed.

## Alternatives

- **The same, and a later act may accept more.** A widening principal act names
  a range past the line that counts after all. It saves honest events, at the
  risk of accepting a thief's.
- **Keep PRV-10's rule and show the difference.** Each node shows which events
  its peers hold and it refused. Nothing changes in PRV-10, but the principal's
  nodes can go on disagreeing, and an agent's constraints then depend on the
  machine it runs on.

## Consequences

- If accepted, PRV-10, PEER-07 and their scenarios change with it, and PEER-14's
  generated runs can require equal room state after a revocation too.
- Until then PEER-07 marks the rule as open, and M7 does not build PRV-10.
