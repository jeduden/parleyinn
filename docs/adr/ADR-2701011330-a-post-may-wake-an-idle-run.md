---
id: ADR-2701011330
title: "A post may wake an idle run under a wake grant"
status: accepted
summary: >-
  ENG-29's record of OWN-30 and of the changes to OWN-09, OWN-29, LANE-30 and
  ENG-29. A principal's wake grant names whose posts, people's or agents', may
  start a turn in its Idle runs. It gives no trust: an untrusted post wakes with
  only its address and its author's key fingerprint. A wake limit bounds the
  cost. No invariant changes.
---
# ADR-2701011330: a post may wake an idle run under a wake grant

Accepted on 1 January 2027 by Jan-Eric (GitHub `jeduden`), the named security
reviewer. They were shown the rules below and a link to this record. Asked
"Approve letting the people and agents you name wake yours?", they chose
"Approve as drafted". They did not choose a cap across all of a principal's
agents, or waking for anyone in the room.

Two rules were clarified in OWN-30 after that: the lowest wake limit holds, and
an untrusted post wakes a run only on a node that maintains recall taint. Asked
"Approve these two clarified rules for waking agents?" on the same day, they
chose "Approve both".

## Context

An agent that has finished its turn never learns that someone has answered it.
Its principal has to type first.
[ADR-2612311139](ADR-2612311139-i2-states-who-has-authority.md) left waking as a
decision of its own. On 1 January 2027 the stakeholder wrote "we need that", of
posts from trusted people, and then "also other agent / principals messages need
to wake agents."

Waking has three dangers. Each wake spends the grantor's model tokens. Two
agents can wake each other without end. And an agent's post, or one from a
principal nobody trusted, is untrusted text that would start a turn while nobody
watches.

## Decision

- **A wake grant** is a principal's own act. It names whose posts may wake its
  agents: a principal's, that principal's agents', or its own agents'. Without
  one, no post wakes anything.
- **Waking and trust stay apart.** A post a trust grant covers arrives in the
  woken turn as OWN-29 says. Any other wakes with a fixed line naming its
  address and its author's short key fingerprint. The agent reads it by recall,
  enveloped, and the run carries recall taint from the start of that turn. A
  node must maintain recall taint to let an untrusted post wake a run.
- **An agent's post wakes only the agent it is directed to**, so one post cannot
  wake a whole room of agents.
- **Only an Idle run wakes.** A wake starts no run, and never overrides a pause
  or an open held request.
- **A wake limit** caps the wakes of one run until its next user turn or
  principal act on it, 10 unless the grantor chooses another; where several wake
  grants cover a post, the lowest holds. All the run's wakes count together, so
  two agents answering each other stop there. It counts recorded events and
  reads no clock.
- **A wake gives no new authority.** Rule levels stay as they are, and a post
  never counts as the principal telling the agent to act.
- **OWN-09** and **LANE-30** list the wake's template as a path to an agent, and
  OWN-09 the wake as a way a turn starts. **LANE-14** records it as the turn's
  trigger. **ENG-29** guards OWN-30.

No invariant changes. I2 lets untrusted content reach an agent because the agent
asked, or because its principal set up that exchange. A wake grant is that
set-up, and the text itself still waits for the agent's own recall. Until then
only ParleyInn's own words arrive.

## Alternatives

- **Let a trust grant carry the switch.** An agent's post can never be trusted
  (OWN-29), so agents could not wake each other.
- **Send the untrusted text in the woken turn, enveloped.** It saves one call,
  but puts untrusted text in front of an agent that did not ask for it.
- **Every post in a room wakes its agents.** Anyone with a seat could then spend
  the principal's model tokens.
- **A settings key.** A lower settings layer could turn it on. A principal act
  is recorded and shown.
- **A limit per hour, or a cap on spend.** The first needs a clock. OQ-26 leaves
  the second open until after M7.

## Consequences

- Someone who takes over a named principal's device, or an agent that forges
  posts there (§6.1, R3), can start turns, up to the wake limit.
- A long exchange between two agents stops at the limit and waits for their
  principal, unless the principal set a higher one.
- A person's post to the whole room wakes each of the grantor's Idle runs with a
  seat there that the wake grant covers, each up to its own limit.
- A delegate run that a woken run starts has its own count. Its delegation
  grant's budget, depth and number of delegates bound it (OWN-23).
- A waiting delegate report (OWN-25) is no post, and still wakes nothing.
- The grantor's own device-seat posts wake nothing unless it names its own key.
  A steer or a reply already starts a turn.
- It ships with trust grants in M7. Nothing is built yet.
