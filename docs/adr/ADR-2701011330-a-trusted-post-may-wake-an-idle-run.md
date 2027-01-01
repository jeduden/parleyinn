---
id: ADR-2701011330
title: "A trusted person's post may wake an idle run, where the grantor allows it"
status: proposed
summary: >-
  ENG-29's record of OWN-30 and of the changes to OWN-09, OWN-29 and ENG-29. A
  trust grant may allow wakes, off unless its grantor chose so, so that a
  trusted person's post starts a turn in an Idle run. A wake limit, a person as
  author and unchanged rule levels bound it. No invariant changes.
---
# ADR-2701011330: a trusted person's post may wake an idle run

Proposed on 1 January 2027. It needs the named security reviewer's approval
(ENG-29).

## Context

A trust grant already sends another principal's posts to the grantor's agents,
but only in a turn that starts for another reason. An agent that has finished
its turn therefore never learns that the person it works with has answered.
[ADR-2612311139](ADR-2612311139-i2-states-who-has-authority.md) left waking as a
decision of its own. On 1 January 2027 the stakeholder wrote "we need that".

Waking has two dangers. Each wake spends the grantor's model tokens, so a flood
of posts is a cost attack. And nobody may be watching when the turn runs.

## Decision

- **OWN-30** lets a trust grant allow wakes. The grantor chooses it when
  recording the grant, and can end it alone without ending the trust.
- **Only an Idle run wakes.** A wake starts no run and harness-resumes none, and
  it never overrides a pause or an open held request.
- **Only a person's post wakes.** A service account, the facilitator included,
  may react to text others wrote, and could form a loop with agents.
- **A wake limit** caps the wakes of one run until its next user turn or
  principal act on it. It is 10 unless the grantor chooses another. Wakes under
  all trust grants count together, so more trusted people do not raise it. It
  counts recorded events, so it reads no clock.
- **A wake gives no new authority.** Rule levels stay as they are, and a post
  never counts as the principal telling the agent to act.
- **OWN-09** names the wake beside a principal act and a delegation as the only
  ways a turn starts. **ENG-29** guards OWN-30. **LANE-14** names the wake as a
  turn's trigger.

No invariant changes. I2 already says that trusted content may reach an agent
unasked, and that the principal limits any trust it gives and can end it. The
post travels a path OWN-09 already lists.

## Alternatives

- **Every trust grant wakes.** Simpler, but trusting what someone writes would
  then also let them spend the grantor's model tokens.
- **A settings key.** A lower settings layer could turn it on. A principal act
  is recorded and shown with the grant it belongs to.
- **A limit per hour.** It needs a clock, and does not stop a slow flood while
  the principal is away.
- **A cap on spend.** OQ-26 leaves it open until after M7. It can join the wake
  limit later.
- **Wake with an opt-in notice, not the post.** The post is trusted and reaches
  the agent in that turn anyway.

## Consequences

- A trusted person whose device is taken over, or whose own unsandboxed agent
  forges their posts (§6.1, R3), can now start turns, up to the wake limit.
- The grantor's own device-seat posts still wake nothing. A steer or a reply
  already starts a turn for them.
- A run whose harness offers no input interface cannot be woken, and OWN-15
  shows that.
- It ships with trust grants in M7. Nothing is built yet.
