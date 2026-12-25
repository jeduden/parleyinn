---
id: ADR-2612251200
title: "Each invariant is a rule, then its lists"
status: proposed
summary: >-
  ENG-29's record of a change to the invariants' form. I1, I2, I4 and I8 become
  a short rule with lists. Words that readers given only the text could read two
  ways are settled as the requirements already settle them. I5 names
  every path a quarantine closes, I2 says delegated text stays untrusted, and I9
  says failing open excuses no loss.
---
# ADR-2612251200: each invariant is a rule, then its lists

Proposed on 25 December 2026. It changes the words of seven invariants, so
ENG-29 asks for a named human security reviewer's approval.

## Context

Two independent reviews of the invariants' text found the same faults. I2 states
its trusted sources twice, once as exceptions and once as a list, and mixes in
what ships when. I4 holds several rules in one paragraph, and I8 holds two. A
reader cannot check one rule without untangling the others.

## Decision

In [docs/srs/invariants.md](../srs/invariants.md):

- **I1** lists its exceptions. ADR-2612251038 records the new one.
- **I2** is a rule and two lists: the trusted sources and the closed paths.
- **I4** lists the boundaries B0 to B3, then what reaches the model, then what
  leaves the machine.
- **I8** separates the home rule from the rule on others' content, which
  drops "kept as theirs" and keeps the two effects it stood for.
- **I3** stays one paragraph and changes as named below.
- **I5** and **I9** stay one paragraph and change as named below.
- I7 and I10 keep their words. ADR-2612251038 records I6's change.

Four agents and two outside models answered questions from the text alone. Some
sentences could be read in two ways that lead to different behaviour. There the
words now say what the requirements already say:

1. I2's device-key source holds only within the key's device scope. The old text
   said it once with the scope and once without (PRV-10).
2. An endorsement is the agent's own principal's, and sends the text exactly as
   that principal confirmed it (OWN-08).
3. A trust grant covers pins and posts alike only from certified device seats,
   within the key's device scope and the trust grant's room or rooms (OWN-29,
   PRV-10).
4. I2 names the delegating agent's principal and the receiving agent's (OWN-23,
   OWN-26), and calls a trust grant a principal act.
5. I3 names each omitted pin by id and gives their number (PIN-08, INJ-05).
6. I4 names the launcher as a B1 component (SEC-01, SEC-29).
7. I8 leaves to I2 whether this principal's own acts, posts and pins from
   another node are trusted.

Two places promise more than the old text, though the requirements already ask
for it:

- **I5** kept quarantined content out of recall only. It now names every other
  path to an agent and every trusted export, and says that only a widening
  principal act changes a restore block (SEC-12).
- **I2** let a delegated task reach another agent outside an envelope, and did
  not say how far to trust it. It now says the text stays untrusted and is
  marked as the delegating agent's, and that the delegate gets no looser rule
  level (PRV-02, OWN-24).

One sentence is new in meaning. I1 allows no loss through a failure, yet I9 lets
the agent carry on when capture fails, and neither said which holds. **I9** now
says: "Failing open excuses no loss: an event a failure loses still breaks I1,
and I6 counts and shows the failure". What the code does on a failure stays the
same (NFR-06). Each such loss is a defect to fix.

The [page on what each invariant enables](../invariants-in-practice.md) says
what each one gives its audiences and binds code to. It is not normative.

## Alternatives

- **Name failure as an exception in I1.** Losing events through a defect would
  then no longer break the contract.
- **Split I4 or I8 into new invariants.** Every requirement traces to an
  invariant by number, so new numbers would touch most of the specification for
  no change in meaning.
- **Drop the shipping condition from I2.** PRV-02 would still hold it for the
  sources, but the contract alone would then trust them too early.
- **Put what each invariant enables under it.** Every copy of the invariants
  would grow, and explanation would read as contract.

## Consequences

- The `invariants` kind in `.mdsmith.yml` declares the lists. `CLAUDE.md` and
  `AGENTS.md` may run to 370 lines, and the `lang-rust` agent to 105 lines and
  1200 tokens, to hold them.
- An agent includes a listed invariant through two leaves, such as `i4.text`
  and `i4.items`. One include of `i4` fails the check.
- I6 stays one paragraph. An include of a two-paragraph section takes only the
  first, with no error.
