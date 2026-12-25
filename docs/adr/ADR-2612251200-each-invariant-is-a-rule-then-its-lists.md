---
id: ADR-2612251200
title: "Each invariant is a rule, then its lists"
status: proposed
summary: >-
  ENG-29's record of a change to the form of I1, I2, I4 and I8. Each becomes a
  short rule followed by its exceptions, sources, paths or boundaries as a
  list. No invariant's meaning changes; the places where the words do more
  than move are named here.
---
# ADR-2612251200: each invariant is a rule, then its lists

Proposed on 25 December 2026. It changes the words of four invariants, so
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
- I3, I5, I7, I9 and I10 keep their words. ADR-2612251038 records I6's change.

Two agents answered 24 questions from the text alone. Sentences both could read
two ways are reworded to say outright whose principal, whose agents
and which key is meant.

The words do more than move in three places, and none lets more reach a model
or leave the machine:

1. I2 gave its device-key exception once without the key's scope and once with
   it. The one list left keeps the key's scope, the narrower reading.
   PRV-10 narrows it further, by rule level and revocation, as before.
2. I2 said "once PRV-10 ships" and "once its requirements ship" inside single
   clauses. One sentence now covers every source and path: each counts only
   once every requirement it cites has shipped.
3. The rule on what the launcher carries moves out of B1's entry and names the
   launcher as a B1 component.

The [page on what each invariant enables](../invariants-in-practice.md) says
what each one gives its audiences and binds code to. It is not normative.

## Alternatives

- **Split I4 or I8 into new invariants.** Every requirement traces to an
  invariant by number, so new numbers would touch most of the specification for
  no change in meaning.
- **Drop the shipping condition from I2.** PRV-02 would still hold it for the
  sources, but the contract alone would then trust them too early.
- **Put what each invariant enables under it.** Every copy of the invariants
  would grow, and explanation would read as contract.

## Consequences

- The `invariants` kind in `.mdsmith.yml` declares the lists. `CLAUDE.md` and
  `AGENTS.md` may run to 360 lines, and the `lang-rust` agent to 105 lines and
  1200 tokens, to hold them.
- An agent includes a listed invariant through two leaves, such as `i4.text`
  and `i4.items`. One include of `i4` fails the check.
- I6 stays one paragraph. An include of a two-paragraph section takes only the
  first, with no error.
