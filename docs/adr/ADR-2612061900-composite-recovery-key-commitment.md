---
id: ADR-2612061900
title: "A key event commits to a composite recovery key, hybrid from the first inception"
status: accepted
summary: >-
  PRV-12's recovery key becomes a composite of an Ed25519 key and an
  ML-DSA-87 key. Each key event commits to one SHA-384 digest that names
  its hash and covers the algorithm set and every public key, and a
  rotation reveals all of them. This is the one part of the post-quantum
  migration that cannot be repaired after a key log exists, so it lands
  before 1.0.0, in place, with the dev stores regenerated. Every
  signature, key and seal carries an algorithm tag, and ML-DSA-87 is the
  one level, recorded as a parameter; SLH-DSA-128s is a reserved id only.
  The stakeholder's ruling of 6 December 2026 chose the level and gates
  1.0.0 on hybrid recovery keys. The security reviewer is the stakeholder,
  `jeduden`, who approved it on pull request 246.
---
# ADR-2612061900: a composite recovery key commitment

Accepted on 6 December 2026. The stakeholder, `jeduden`, the named
security reviewer under ENG-29, approved it and consented to the PRV-12
and PRV-17 changes in a comment on pull request 246.

## Context

PRV-12 has each key event commit by digest to its recovery key's public
key. A rotation reveals that key and commits the next. Today the digest
is a SHA-256 over 32 Ed25519 bytes. If the first rotation reveals a
classical-only key, the next commitment is classical too, and nothing
upgrades it without trusting the key a quantum attacker could forge. A
hash hides a public key until its rotation, so a commitment over both
keys keeps the recovery key out of a quantum attacker's reach until
then. Existing commitments cannot be upgraded afterwards.

The stakeholder ruled on 6 December 2026 that ML-DSA-87 is the one level
for keys, certificates and long-term seals (the seal PRs #240 and #243).
SLH-DSA-128s is a reserved id only. 1.0.0 waits for hybrid recovery keys.
Before 1.0.0 ParleyInn keeps no backward compatibility, so the format
changes in place.

## Decision

It supersedes in part ADR-2610142219, whose recovery keys are Ed25519.
It amends the commitment digest of ADR-2610142218.

- **Tag.** Every signature, public key, seal and key-list line names its
  algorithm, `ed25519` or `ml-dsa-87`, and the signed bytes name the
  algorithm set, so a downgrade cannot strip one. The set is a recorded
  parameter, so a level change is a rotation, not a format change.
  `slh-dsa-128s` is reserved in the registry and implemented only when a
  requirement needs it.
- **Composite recovery key.** An Ed25519 key and an ML-DSA-87 key, minted
  together. A rotation or revocation it signs needs a valid signature from
  every key of the set over the same bytes (PRV-17).
- **Custody.** An authenticator supplies each half it can hold, its private
  key never on the node, as before the change. ParleyInn mints and keeps only
  the halves it cannot hold, until each leaves the node. A rotation needs
  both signatures, so a compromised node alone cannot forge one.
- **Commitment.** One digest, SHA-384, naming its hash: the hash of a
  fixed label, the algorithm set and each public key in the set's order.
  Inception and every rotation commit to the next composite; a rotation
  reveals every public key. Key ids and fingerprints stay SHA-256, as
  ADR-2610142218 has them, until an ENG-29 record moves them.
- **No classical start.** The ML-DSA crate's ADR (ENG-18, ENG-26) lands
  before 1.0.0, ahead of the first hybrid key. Until it does, no store
  holds a key log worth keeping.
- **In place.** A store of an older format is refused with a counted,
  audited error and a regenerate instruction (I6). No old-format reader.

## Alternatives

- **A reserved second slot, with classical keys until a sweep.** The
  first rotation reveals a classical-only key: rejected.
- **A commitment over Ed25519 only, a hybrid key added at rotation.**
  Same weakness.
- **ML-DSA-65 keys, SLH-DSA anchors.** Overruled by the 6 December ruling.

## Consequences

- PRV-12's scenario stays `@pending` and carries the new commitment steps.
- Signing stays out of every rebuild path (I10), since ML-DSA may be
  randomized; verification is a pure function of bytes and the key set.
- A PQ verification failure rejects the object, counted and audited, and
  never accepts unverified content (I2, I6, I9).
- Custody of the Ed25519 half does not change for a node with an
  authenticator. No authenticator holds ML-DSA-87 today, so such a node
  keeps that half until it leaves the node.
- A signature grows by about 4.6 KB per ML-DSA-87 signature; key events
  and certificates are rare, so the store barely grows.
- Left to later records: verification policy (`accept-classical`,
  `require-hybrid`), hybrid transport for B2, the release-signing gate.
