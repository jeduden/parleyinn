---
id: ADR-2612061440
title: "Short-term and long-term seals, ML-DSA-87 now and SHA-384"
status: accepted
summary: >-
  On the stakeholder's choice of 6 December 2026, REC-18 gains two kinds
  of seal: a short-term seal, one Ed25519 signature within 2 s of an
  unsealed append, and a long-term seal, Ed25519 plus ML-DSA-87, at a
  run's stop, a rotation, before a range leaves the node and every 5
  min. REC-19 moves the core's sealing from after each append to the 2 s
  rule, which settles OQ-40's seal cadence. The long-term algorithm is a
  node setting and SLH-DSA-128s is the next registry entry. REC-31 moves
  every digest of the record to SHA-384, naming its hash, with SHA3-384
  reserved. REC-31 moves the chain head that
  PRV-12 and PRV-16 carry, and the named human security reviewer,
  Jan-Eric (`jeduden`), approved that on 6 December 2026 (ENG-29).
---
# ADR-2612061440: short-term and long-term seals, ML-DSA-87 now and SHA-384

Accepted on 6 December 2026, on the stakeholder's choices in the project
thread "Report on seal overhead of hybrid signing". It chooses between
the seal options of the post-quantum migration plan (§5.4) and records
the numbers that decided it. REC-31 moves the chain head that PRV-12
and PRV-16 carry to SHA-384, so ENG-29 asks for a named human security
reviewer's approval. Jan-Eric (`jeduden`) gave it on 6 December 2026
by choosing "Approve" on that question in the project thread. The
digests PRV-13 names, and key fingerprints and ids, move in a later ADR.

## Context

REC-18 and REC-19 are `@pending` (M7), so no seal exists to migrate. The
plan offered option A (Ed25519 seals plus a hybrid checkpoint seal) or
option B (every seal hybrid), and the design (D9) moved on to
lifetime-tiered anchoring. REC-19 also had the core seal "after each
append" (OQ-40). The decision needed measurements, taken on 6 December
2026 from the golden store, the 41 recorded sessions under
`testdata/claude-code` and release builds of `ed25519-dalek`, `ml-dsa`
0.1.2, `slh-dsa` 0.2.0, `sha2` and `sha3`, on one core of a 2.1 GHz cloud
Xeon.

- **Cadence.** The recorded sessions hold 1,893 events and, under the 2 s
  rule, 153 seals: 12.4 events per seal. An event costs 3,259 bytes in
  the golden store.
- **Size.** A raw short-term seal is 170 bytes, a long-term seal with
  ML-DSA-65 3,481 and with ML-DSA-87 4,799, with SLH-DSA-128s 8,028.
  The same seal as hex JSON is 387 and 7,018 bytes for ML-DSA-65.
- **Time.** ML-DSA-65 signs in 845 µs at the median and 5.2 ms at p99,
  ML-DSA-87 in 921 µs and 5.0 ms; both verify in 105 and 157 µs.
  SLH-DSA-128s signs in 1.1 s. SHA-256 hashes 1 KB at 1,719 MB/s, SHA-384
  at 617, SHA3-256 at 439 and SHA3-384 at about 330 on this machine, which
  has hardware SHA-256 instructions.

## Decision

- **Two kinds of seal (REC-18).** A short-term seal is one Ed25519
  signature over the writer id, a seq and the chain head, made within 2 s
  of an unsealed append. A long-term seal carries a second, post-quantum
  signature over the same bytes. Every address range shows one of three
  seal classes: `unsigned`, `short-term sealed` or `long-term
  sealed`, and the seal it rests on.
- **When a long-term seal is made (REC-30).** At a run's stop, at a
  seat-key rotation, before a sealed range leaves the node, and at least
  every 5 min while the writer is active. No setting raises that interval
  above 1 h, a ceiling this record sets, and a failed or overrunning
  long-term signature is counted and audited, never delaying a short-term
  seal.
- **Algorithms (REC-30).** Ed25519 plus ML-DSA-87 now. The second
  algorithm is a node setting naming a registry entry. Ed25519 plus
  SLH-DSA-128s is the entry after it, under its own accepted ADR and
  crate decision (ENG-18, ENG-26). A change is a seat-key rotation:
  every signature names its algorithm, the signed bytes name the set,
  and a key declares its set, so earlier seals stay verifiable and no
  signature can be stripped.
- **OQ-40's cadence (REC-19).** The core, and a paired phone, seal
  within 2 s of any unsealed append, never after each append. Who holds
  the key stays open.
- **Hash (REC-31).** Every digest of the record's hash chain,
  commitments, seals and canonical digests, but the arrival digest
  PRV-13 names, is SHA-384 and
  names its hash. The registry reserves SHA3-384 and SHA-512. A
  verifier refuses a digest whose hash it does not know. The audit
  chain's digests (OPS-02), receipts' check-entry digests and the release
  executable's digest stay SHA-256 until a record of their own moves them.

## Why

- **Cost follows cadence.** At 12.4 events per seal a hybrid seal on each
  one would add 9 % to the event bytes, 89 % at the 2 s ceiling, and
  more than the events if each append were sealed. A short-term seal on
  every window with a long-term seal every 5 min adds about 1.4 % for a
  developer running five agents.
- **Signing time is not the reason.** ML-DSA-87 signs inside 6 ms, so the
  2 s bound would hold for every seal. Storage, synchronisation and the
  cost of verifying every seal decide it.
- **The window is bounded.** After an Ed25519 break an attacker could
  forge only the short-term seals newer than the writer's newest
  long-term seal: none after a clean stop, at most one interval of seals
  after a crash, 5 min by default. The chain is SHA-256 now and SHA-384
  later; a seal commits to its head by hash, so one long-term seal
  covers all earlier events.
- **SHA-384 follows the CNSA 2.0 profile** the advisory of December 2026
  names, at 2.9 % more event bytes and a short-term seal 32 bytes
  larger. It is slower than SHA-256 on this machine and faster on a
  CPU without SHA-256 instructions (inferred).

## OQ-40 outcomes

Sealing within 2 s of an unsealed append instead of after each append
makes about 186 core seals an hour per active writer, where the recorded
sessions' 2,166 events an hour would make 2,166: 91 % fewer. At 202
bytes, that is 38 KB an hour in place of 437 KB. A component's newest
appends are unsigned for up to 2 s, not for none, and show as such
(REC-18). The core needs one seal timer per writer it holds, not one
signature per append.

## ADR-2610142218 on acceptance

[ADR-2610142218][hash] fixed the record's hash to SHA-256.
[ADR-2612061441][succ] replaces it,
with the `sha2` crate's SHA-384 and HMAC-SHA-384 for the commitment, and
the old record is marked superseded in the same change. The audit
chain stays SHA-256, and digests PRV-13 names, and key fingerprints and
ids, keep SHA-256 until an ADR under ENG-29 moves them.

## Alternatives

- **Every seal long-term (option B).** Uniform to verify, about 9 to
  89 % of the event bytes, and a post-quantum signature on the 2 s path.
- **Hybrid checkpoints only at run stop.** Leaves a crash's whole run
  forgeable after a break.
- **MAC seals, signing at the boundary.** Fail SEC-10, SEC-27, blind
  peers and REC-23 (design §14).
- **SHA-512/256 or SHA3-256.** The first keeps 32-byte digests and meets
  no CNSA rule; the second is the slowest and no stronger against a
  quantum attack. SHA3-384 stays a reserved id.
- **ML-DSA-65.** Smaller (3,481 bytes), at the NIST category below the
  CNSA 2.0 level SHA-384 pairs with.

## Consequences

- REC-18, REC-19 and OQ-40 change, and REC-30 and REC-31 are new, each
  with its scenario `@pending` (`features/record.feature`,
  `features/record-seals.feature`). Before 1.0.0 no old format is read.
- Hybrid keys and the signature list land first (plan Phase 1, 4); a
  PQ crate needs its own ADR (ENG-18, ENG-26). The M1 code hashes with
  SHA-256 until REC-31 ships, in place and with fixtures regenerated.
- The domain model's seat key gains the short-term seal, the long-term
  seal and the seal class.
- Open: the long-term interval's 1 h ceiling, which this record sets;
  SHA3-384 speed on a machine without SHA-256 instructions; and the
  stakeholder's reading of a cheaper attack on Ed25519, for which no
  source exists yet, which could shorten the interval.

[hash]: ADR-2610142218-hash-sha2.md
[succ]: ADR-2612061441-hash-sha2-sha-384.md
