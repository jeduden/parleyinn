---
id: ADR-2612220801
title: "A node rejects Ed25519-only objects from the start"
status: accepted
summary: >-
  Device, principal, token, confirmation and sandbox signer keys are Ed25519 and ML-DSA-87
  composites, every signature ParleyInn defines is hybrid but a short-term
  seal and a seat key's countersignature, and a node rejects an
  Ed25519-only object with no setting to accept one (PRV-19, guarded by
  ENG-29). Approved by the security reviewer on 23 December 2026.
---
# ADR-2612220801: a node rejects Ed25519-only objects

Proposed on 22 December 2026. It records the stakeholder's ruling of 8
December 2026 that a node requires hybrid signatures from the start. It
decides the verification policy that ADR-2612061900 left to a later
record. It adds PRV-19 and puts it in ENG-29's list, so ENG-29 asks for
a named human security reviewer's approval.

## Context

ML-DSA-87 is the one level for keys, certificates and long-term seals
(rulings of 6 December 2026). A verifier that also takes classical
signatures lets an attacker who breaks Ed25519 leave the post-quantum
half out. Before 1.0.0 ParleyInn keeps no backward compatibility, so no
classical object has to stay readable.

## Decision

- PRV-19 holds the rule. There is no `accept-classical` mode and no
  cutover date.
- The verifier takes the algorithm set from the signing key, never from
  the signed object.
- A short-term seal stays one Ed25519 signature (ADR-2612061440). A seat
  key's countersignature proves possession only; trust rests on the
  device or token key's two signatures.
- A room act is not an exception: a seat key that signs one is a
  composite.
- A composite seat key's seat certificate covers both public keys. This
  replaces REC-30's declaration signed by the seat key alone, which a
  broken Ed25519 key could forge with the attacker's own ML-DSA key.
- A third party's signature format, a commit signature or a presence
  proof, is outside the rule.
- A sealed range from another node or a paired phone needs a long-term
  seal through its head.

## Alternatives

- **A policy setting that accepts classical objects.** Leaves a downgrade
  path into I2 and I8 trust: rejected.
- **Room acts stay Ed25519, like short-term seals.** Smaller and needs no
  post-quantum seat key before seals ship, but a broken Ed25519 then
  forges room acts.

## Consequences

- A seat key needs its post-quantum half when the first room act ships,
  not only when seals do.
- A sender whose long-term signature fails has its range refused until
  one succeeds.
- Signatures grow by about 4.6 KB each (ADR-2612081000).
- PRV-19's scenario stays `@pending`.

## Approval

`@jeduden` is the stakeholder and the named security reviewer. They
approved this record on 23 December 2026, in a [PR comment][ok]. They
also consented there to the change of ENG-29. That change is in
docs/srs/10-engineering-quality.md. The comment names ADR-2612220800.
That was this record's id then. Another record on main now has it.
The text approved is that of commit
669a5e1aeeffeaff0a4a679631f7ebbbf33caff1. Apart from merges of main,
these changed since:

- this record's status, its summary and this section;
- a sentence in ENG-29 and in PRV-19 that points to this record;
- ENG-42 and its scenario now define the device key list's lines;
- ENG-43's scenario names that list;
- PRV-19 and its scenario say "sandbox signer", and no longer call a line
  of that list Ed25519-only but one without its ML-DSA-87 key;
- the domain model words the composite seat key's exception inside the
  definition of a composite, and shortens that page's summary.

ENG-29 lets the merged text land only with the stakeholder's `/consent`
to the diff of each file that holds it (ENG-21, ADR-2612222200). That
consent is bound to those diffs, so it approves the final text, these
changes included.

[ok]: https://github.com/jeduden/parleyinn/pull/286#issuecomment-8006947720
