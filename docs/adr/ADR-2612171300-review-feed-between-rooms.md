---
id: ADR-2612171300
title: "A review feed carries named event classes from a work room to a review room"
status: accepted
summary: >-
  A reviewer is blind by structure: it holds a seat only in a review
  room, and a principal-authorized review feed copies only named event
  classes into it. A deterministic stage decides what crosses, an agent
  may only narrow that set, and one contract runs over a file, a peer
  link and a service. Findings stay untrusted. Accepted by its named
  security reviewer (ENG-29).
---
# ADR-2612171300: a review feed between rooms

Proposed on 17 December 2026, on the stakeholder's intent of 15 and 17
December 2026: a reviewer runs beside the agent, sees the agent's work
as it is written and reports near time, and does not see the agent's
context. It adds a bridge between two rooms and rests on I2, I4 and I8,
so ENG-29 asks for a named human security reviewer's approval.
Accepted on 18 December 2026 with the approval of Jan-Eric (GitHub
`jeduden`), the named security reviewer. It changes no invariant's
wording.

## Context

Hooks, subagents and `claude -p` do not give a reviewer that works in a
sandbox. A separate process has no login there. A hook subagent returns
free text straight into the agent (I2). The agent can edit the hook
settings. A blind adversarial review of that design on 15 December 2026
found each of these.

A room already holds what a reviewer needs. A node serves a room only to
seats in it (PEER-02), so what a review room never receives, its seats
cannot recall. A cross-room post and a signed export bundle already move
content between rooms (LANE-29, SEC-26). Missing is a standing, filtered
flow from one room into another that a principal authorizes once.

## Decision

1. **Two rooms.** The agent works in a work room. A reviewer's
   principal holds a seat only in a review room. The reviewer runs as
   its own agent in its own sandbox with its own login, so no
   credential crosses sandboxes. One work room may feed several review
   rooms, each with its own rule set.
2. **A review feed is a principal act.** The work room's principal
   records a standing subscription: the review room, the event classes,
   the rule set's version. It is a widening principal act, recorded,
   shown in both rooms and revocable as a cut act by either principal.
   A feed carries nothing until the review room's principal has
   recorded an acceptance of it, unless that principal is the work
   room's own (LANE-37).
3. **A deterministic stage decides.** What crosses is a pure function of
   the work room's logs, the subscription and a cursor. It reads no
   clock and no randomness (I10), so a replay yields the same bytes. It
   forwards events verbatim by address and never rewrites one (I1). The
   first classes are file changes and tool output of run seats. User
   prompts, model replies and reasoning are not classes. Secret
   redaction (SEC-08) runs before anything leaves, and an unresolved
   hit withholds the event and counts it (I6). That departs from SEC-26's
   fail closed, on purpose: a standing feed that stops blinds the
   reviewer. The principal's review of withheld classes stands in for
   the per-export review step, as a recorded act the first feed needs.
4. **A bundle, as SEC-26 defines.** The stage writes a signed bundle of
   ranges. A withheld event keeps its chained header, so the receiver
   verifies the chain across it. The review room imports the bundle as
   foreign and untrusted (I8, REC-23). The feed is one direction.
5. **An agent may only narrow.** An optional feeder seat on the work
   side proposes which allowed events to forward, as signed room acts,
   with notes. The allow-list is a ceiling. The stage re-checks every
   proposal, drops what lies outside it and counts the drop (I6). The
   feeder adds no class, edits no event and holds no key of the
   stage's. Its notes arrive as untrusted annotations. The core calls no
   model and starts no program for it (I4).
6. **Findings do not flow back by themselves.** The reviewer posts in
   the review room. Those posts are untrusted for the work room's
   agents. They reach one only by its recall, enveloped; on a
   principal's endorsement (OWN-08). No trust grant covers a review
   seat's post, whichever seat wrote it (LANE-40), so OWN-29's fixed
   template never carries one. The feed writes to no agent and opens
   no I2 path. A reverse feed would be a separate
   principal act and still land as untrusted posts (LANE-29).
7. **Pull, not push.** The reviewer reaches the feed's events through
   its own recall, enveloped, and polls it. An opt-in notice (INJ-10)
   may tell it that new events arrived. Near time is the polling
   interval plus the carrier's delay.
8. **One contract, three carriers.** The subscription, classes, cursor
   and bundle stay the same. In a sandbox the carrier is a file or git
   ref the stage writes into the review room's home, with no network
   (B0). Between nodes it is peer sync (B2, M8). A service is a node the
   principal runs or enrolls, not a central or third-party relay (I4,
   CON-06), and hosts rooms or relays bundles (B2, B3). A carrier that
   needs a socket obeys I4's boundaries and ENG-29's prototype rule.
9. **A review room inside the sandbox.** It works, with less security.
   A node inside leaves the residual risks R3, R5 and R8 of the threat
   model (§6.1) open for its own runs, since its home belongs to the agent.
   The reviewer's own node keeps a replica, so I1 holds there, but the
   agent can rewrite its own copy.
10. **Blindness is structural.** The review room's home holds only fed
    classes, so no recall by a seat of it returns the work room's
    reasoning or conversation. A scenario proves this by recall.

## Landing

The SRS, the domain model and the scenarios change only once this record
is accepted. "Review feed", "review room" and "review seat" enter the
domain model first, with the domain-model agent's review. Each new
requirement lands with its scenario, `@pending` until written. They
trace I1, I2, I4, I6, I8 and I10. Code for the stage stays a prototype
until acceptance.

## Alternatives

- **Hooks that review in the same session.** Rejected. They need the
  session's login, return model text straight to the agent, and the
  agent can remove them.
- **One shared room, blindness by recall scope.** Rejected. It depends
  on the reviewer's discipline, and prompt injection can break it.
- **Push findings into the agent.** Rejected. It is a new I2 path.
- **An agent chooses what crosses, with no ceiling.** Rejected. A
  poisoned selector could leak the reasoning.

## Consequences

- A reviewer works in any sandbox with its own login and no credentials
  moved.
- With the review room on a node outside the agent's reach, the agent
  cannot switch the reviewer off, since the reviewer holds its own keys
  and node. With the review room inside the agent's sandbox it can: it
  owns that home (R3, R5, R8). It can stop the feed or silence the
  reviewer, and the review room's gap in events is the only trace, so
  that case is a convenience, not a control.
- Near time is polling, not push. A reviewer that wants the context must
  be given it by a principal, which is visible.
- One review feed contract carries the sandbox case now and the online
  case later.
- Open for the reviewer: the first class list, the bundle's size and
  cadence, the feeder's evaluation cases (ENG-32), and the command and
  term names.
