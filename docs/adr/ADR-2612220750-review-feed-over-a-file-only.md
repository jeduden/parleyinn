---
id: ADR-2612220750
title: "A review feed travels as a file only, and no trust grant covers a review post"
status: accepted
summary: >-
  Keeps the review feed between a work room and a review room, but its
  bundle travels only as a file between homes of one OS user, and no
  trust grant covers a review seat's post. Supersedes ADR-2612171300.
  Accepted by its named security reviewer (ENG-29).
---
# ADR-2612220750: a review feed over a file only

Proposed and accepted on 22 December 2026 with the approval of Jan-Eric
(GitHub `jeduden`), the named security reviewer (ENG-29). It narrows
ADR-2612171300 and changes no invariant's wording.

## Context

ADR-2612171300 let a review feed travel by file or git ref, by peer sync
and through a service, and let a trust grant covering a reviewer's key
bring a finding to the work room's agent. Writing its requirements
showed two gaps. PEER-02 serves a node's peers no other room's events
but cross-room posts, so peer sync cannot carry a feed without widening
it. A trust grant over a review post puts text shaped by the work room's
own output back into the agent without a recall.

## Decision

This record supersedes ADR-2612171300 (ENG-26). Its points stand as
below.

1. **Two rooms.** The agent works in a work room. A reviewer's principal
   holds a seat only in a review room, as its own agent with its own
   login. One work room may feed several review rooms.
2. **A review feed is a principal act.** The work room's principal
   records a feed subscription, a widening act. Ending the feed is a cut
   act of either principal.
3. **A deterministic stage decides.** What crosses is a pure function of
   the work room's logs, the subscription and a feed position (I10). The
   first feed classes are file changes and tool output of run seats.
   User prompts, model replies, reasoning and recall results do not
   cross. Secret redaction (SEC-08) and SEC-26's publish-only redaction
   run first, and an unresolved hit withholds the event (I6).
4. **A feed bundle.** The stage writes a signed bundle. A withheld event
   keeps its chained header. The review room imports it untrusted (I8),
   and the feed runs one way.
5. **An agent may only narrow.** A feeder seat proposes which allowed
   events to forward. Its posts are model text and never cross.
6. **Findings do not flow back by themselves.** A review seat's post is
   untrusted for the work room's agents and reaches one only by its
   recall, enveloped, or by a principal's endorsement (OWN-08). No trust
   grant covers it.
7. **Pull, not push.** The reviewer reaches the feed's events through its
   own recall, and an opt-in notice (INJ-10) may tell it of new ones.
8. **One carrier: a file.** The stage writes the bundle to a file in the
   review room's home, with no network (B0), when both homes belong to
   the OS user running the stage. Peer sync, a git ref and a service
   carry no feed bundle. Each needs its own requirement and record.
9. **A review room inside the sandbox** works with less security: R3, R5
   and R8 stay open for its own runs, since its home belongs to the
   agent. Widening acts there need OWN-22's risk acceptance, and each
   gap in its events is shown (LANE-41).
10. **Blindness is structural.** The review room's home holds only what
    the feed copied and its own seats' acts and posts. This bounds what
    ParleyInn's recall returns, not what a process of the same OS user
    can read by path.

## Alternatives

- **Widen PEER-02 and keep peer sync.** Rejected for now. It serves one
  room's writers' events to another room's seats over a network.
- **Keep the trust grant path.** Rejected for now. It can be added later
  by a record that names its safeguards.

## Consequences

- A reviewer runs on the same machine as the agent, or in its sandbox.
  A reviewer on another machine waits for a later requirement.
- A finding reaches the agent only by recall or endorsement.
