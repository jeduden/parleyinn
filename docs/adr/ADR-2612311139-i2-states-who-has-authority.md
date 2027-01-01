---
id: ADR-2612311139
title: "I2 states who has authority, and OWN-09 lists the paths"
status: accepted
summary: >-
  ENG-29's record of a change to I2, I4, I8, I10, OWN-09 and ENG-29. I2 states
  its intent first: only an agent's principal has authority over it. The closed
  list of paths to an agent moves to OWN-09, which ENG-29 now guards. I4, I8 and
  I10 open with their intent. I2 states the trust limits in general words and
  PRV-02 keeps them exactly, so the contract is broader and behaviour is not.
---
# ADR-2612311139: I2 states who has authority, and OWN-09 lists the paths

Accepted on 31 December 2026 by Jan-Eric (GitHub `jeduden`), the named
security reviewer. Shown the full text, they were asked "May I open the pull
request with this text? It would also move the list of paths to OWN-09 under
your approval, and change `.mdsmith.yml` so that I2 can have two paragraphs."
They answered "yes. lets go". Six changes came afterwards. Shown each one and
asked "Approve these final wording changes as security reviewer?", they chose
"Approve all six" on the same day:

- I2 trusts "ParleyInn's own words", as PRV-02 already does.
- I2 leaves untrusted whatever ParleyInn cannot "verifiably" tie to a source.
- I2 says "delegate" where the text shown said "hand" a task, the domain
  model's word.
- ENG-29 also guards PRV-04 (the attended mark and the deployment mode), RCL-04
  and SEC-06 (the envelope) and LMK-03 (safe names).
- The introduction adds "yet every rule binds as written".
- B3 keeps its old sentence, which the text shown had shortened.

On 1 January 2027 they were asked "Approve adding OWN-10 and VIEW-15 to ENG-29's
protected list?" and chose "Approve and fix now". OWN-10 keeps a delegate no
freer than its delegating agent, and VIEW-15 keeps authored text out of a
structural envelope.

## Context

I2 opened with "No automatic path from untrusted content to the model" and then
listed sources and paths by requirement id. Jan-Eric read it as asking for human
review of every interaction. It never did: an agent recalls, reads and posts on
its own. But the text hid its intent behind its lists. It also cited
requirements that themselves trace to I2, which is circular, and
[ADR-2612251200](ADR-2612251200-each-invariant-is-a-rule-then-its-lists.md) left
that open.

Two outside models then answered questions from the draft text alone. The first
round matched the expected answer in 19 of 21 cases, the second in 24 of 25. The
case left open, whether a post may wake an agent, is OWN-09's to answer: it may
not.

## Decision

[docs/srs/invariants.md](../srs/invariants.md) says that the first sentence of
each invariant is its intent, and the rest is read in its light.

- **I2** says who has authority over an agent, what may be trusted, how trust is
  given and ended, and how untrusted content is held. It names no requirement.
  PRV-02 keeps the exact trusted sources. "ParleyInn's own words" stands for the
  structural events and launcher records PRV-02 trusts.
- **OWN-09** holds the closed list of paths I2 held, each with its limits, and
  says that no other write exists. Its rule on starting a turn is unchanged.
- **ENG-29** guards OWN-09, so a new path still needs an accepted ADR and the
  stakeholder's consent. It names the requirements that carry out I2, since I2
  no longer names any itself.
- **I4** opens with what a reader relies on: ParleyInn's own components send
  data off the machine only where the principal turned them on. B1 says that a
  loopback listener demands a secret, as SEC-20 and SEC-29 require. B3 keeps
  its words.
- **I8** opens with the home and the trust each principal keeps.
- **I10** opens with what decides: the record and the node's keys.

## Alternatives

- **Keep the lists in I2.** A reader meets the mechanism before the principle,
  and the circle stays.
- **Move the list and leave ENG-29 as it is.** A path could then be added with
  no security review.
- **State the intent in a separate page.** The contract itself must say what it
  is for.
- **Let a trusted post wake an agent.** That is a new power, not a rewording. It
  needs a decision of its own.

## Consequences

- I2 no longer names the certified device key, the attended mark or the
  `interactive` mode that tie words to a principal. PRV-02, PRV-04 and PRV-08
  hold them, and ENG-29 guards all three, PRV-04 newly. Loosening one is no
  longer a change to I2's words, but still needs an accepted ADR and consent.
- The `invariants` kind in `.mdsmith.yml` declares two paragraphs for I2. An
  include of `i2` alone would take only the first, with no error. No agent
  includes I2 that way today; one that does must take in both.
- A read-only agent cannot hand a task to a writing agent and have it write, as
  OWN-10 and OWN-24 already say. I2 now says so too.
- Text that said "the paths I2 lists" now points to OWN-09, and "the sources I2
  lists" to PRV-02.
