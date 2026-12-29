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
approved this record on 23 December 2026 at 20:03 UTC, in a [comment][ok]
on the pull request that brings it. The text approved is that of commit
669a5e1aeeffeaff0a4a679631f7ebbbf33caff1, the pull request's head at that
time ([the SRS as approved][srs]).

The comment calls this record ADR-2612220800. That was its id until 11:18
UTC that day, when it gave the id up to a record on MessagePack. That
record had landed on main at 10:26 UTC, already accepted, and ENG-29 asks
no approval of it. So the comment, on this pull request, approves this
record.

This record, PRV-19 and ENG-29 land word for word as the approved commit
has them, but for:

- this record's status, the last sentence of its summary and this
  section;
- the last sentence of PRV-19 and of ENG-29, each of which points to this
  record;
- ENG-29's words on consent. They came with a merge of main, and the same
  reviewer approved them in ADR-2612222200.

PRV-19 names "a sandbox signer key" and refuses an Ed25519-only line of
the device key list. Both are the approved commit's own words. Commits
282702d and d9cff19 reworded them after the approval, and commit ef3f5d5
put the approved words back. So PRV-19 lands with no wording the reviewer
did not approve but that last sentence.

What else changed since the approved commit is text ENG-29 does not
guard:

- ENG-42 and ENG-44 say what PRV-19 asks of the device key list and of
  `parinn result-receipt check`, and their scenarios and ENG-43's follow;
- PRV-19's scenario follows its text more closely, and also checks what
  trust in a seat key rests on and that the seat key alone adds no key;
- the domain model counts a line of that list without its ML-DSA-87 key
  as Ed25519-only, and words the definition of a composite anew.

[srs]: https://github.com/jeduden/parleyinn/tree/669a5e1a/docs/srs
[ok]: https://github.com/jeduden/parleyinn/pull/286#issuecomment-8006947720
