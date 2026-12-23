---
id: 2612220753
title: "The post-quantum format break"
status: "🔳"
summary: >-
  One format break before 1.0.0: every record digest moves to SHA-384,
  keys and signatures name their algorithm, and recovery keys, device
  keys, seat certificates, key events and result receipts become hybrid
  Ed25519 and ML-DSA-87.
model: opus
depends-on: [2609292012]
---
# The post-quantum format break

## Goal

Change the stored formats once, before 1.0.0, so that no record or key
log starts classical-only.

## Context

The stakeholder ruled on 6 and 8 December 2026. ML-DSA-87 is the one
level. 1.0.0 waits for hybrid recovery keys. A node requires hybrid
signatures from the start. Release signing waits for Sigstore.

Already landed:

- [REC-30 and REC-31](../../docs/srs/05-functional-requirements.md) with
  ADR-2612061440 and ADR-2612061441: long-term seals,
  and SHA-384 for every digest of the record.
- [PRV-17](../../docs/srs/05e-provenance-requirements.md) with
  ADR-2612061900: the composite recovery key and its
  SHA-384 commitment. That ADR also gives every signature, public key
  and key-list line an algorithm tag.

Not landed:

- No requirement on main makes a device key, a seat certificate, a key
  event or a result receipt hybrid. Phase 6, pull request #286, writes
  PRV-19 for that.
- Phase 5 linked `ml-dsa` and accepted its ADR, ADR-2612081000.
  Phase 7's recovery key is its first caller in the core.

Reused: the `sha2` crate already in the core, the key and record crates,
the golden home's `regenerate` test, and the store's refusal of an
encoding it does not write. Searched and rejected: a migration or a
dual reader, which the no-compatibility rule rules out.

## Rules for every phase

- Change formats in place. No old-format reader, migration or shim.
- A phase that changes a stored format regenerates the golden home with
  `cargo test -p parinn --test e2e_golden_home -- --ignored regenerate`.
  When two such pull requests collide, the later one regenerates again.
- A dev store may break in more than one phase. Its owner regenerates it.
- No release is cut until every phase has landed.
- Ids, fingerprints, the audit chain, check-entry and executable digests,
  transcript source digests and the digests PRV-13 names stay SHA-256.
- One thread takes one phase and ends when its pull request merges.

## Out of scope

- Seals, long-term ones included (REC-18, REC-19, REC-30): no seal
  exists yet. They arrive with their signature list in M7.
- The hybrid peer link and phone pairing, with the peer work.
- Post-quantum release signing, until Sigstore ships it.
- The MessagePack encoding of the record, chosen on 4 December 2026. It
  has its own plan, 2612220757. Phase 8 waits for that plan's phase 5,
  so hybrid certificates are written once, over the final bytes.

## Tasks

1. Move the record's digests to SHA-384: phases 1 to 3
2. Name the algorithm of every key and signature: phase 4
3. Link ML-DSA-87: phase 5
4. Write the missing hybrid requirements: phase 6
5. Make keys, certificates and receipts hybrid: phases 7 to 9

## Execution

Phases 1, 4 and 5 can start now, side by side. Phase 6 is in pull
request #286. Each other phase
starts once the phases it needs have merged. "MP 5" is phase 5 of plan
2612220757.

| Phase | Model | Needs      | Gate                                                            |
| ----- | ----- | ---------- | --------------------------------------------------------------- |
| 1     | opus  | none       | `@REC-17` passes with a SHA-384 commitment that names its hash  |
| 2     | opus  | 1          | `parinn verify` exits 3 on an unknown hash and counts it        |
| 3     | opus  | 2          | `parinn verify` passes on SHA-384 canonical digests only        |
| 4     | opus  | none       | An untagged key or signature is refused; `@PRV-11` passes       |
| 5     | opus  | none       | The reach test, `cargo deny` and the ENG-18 scenario pass       |
| 6     | opus  | none       | Pull request #286 merges, with its ENG-29 approval              |
| 7     | opus  | 1, 4, 5    | The genesis step of `@PRV-12` holds on the composite commitment |
| 8     | opus  | 6, 7, MP 5 | An Ed25519-only certificate is refused, counted and audited     |
| 9     | opus  | 4, 5, 6    | `result-receipt check` refuses an Ed25519-only receipt          |

## Phases

<?catalog
glob:
  - "phase-*.md"
  - "phase-*.result.md"
sort: numeric:n
header: |

  | # | Status | Phase |
  |---|--------|-------|
row-expr: |
  [if result {
    "|  | ↳ | \(summary) |"
  }, if !result {
    "| \(n) | \(status) | [\(title)](phase-\(n).md) |"
  }][0]
footer: |

?>

| #   | Status | Phase                                                                                                                                                                                                                                                                   |
| --- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | ✅     | [The commitment is SHA-384 and names its hash](phase-1.md)                                                                                                                                                                                                              |
|     | ↳      | The commitment is HMAC-SHA-384 and reads `sha384:`. The record crate has a record digest type whose text names its hash. Merged in pull request #287.                                                                                                                   |
| 2   | ✅     | [The hash chain is SHA-384 and an unknown hash is refused](phase-2.md)                                                                                                                                                                                                  |
|     | ↳      | Each writer's hash chain is SHA-384 and names its hash. A digest of another hash, and a store of an older encoding, are refused, counted, audited and exit 3.                                                                                                           |
| 3   | ✅     | [Canonical digests are SHA-384](phase-3.md)                                                                                                                                                                                                                             |
|     | ↳      | The search index's canonical digest and a tombstone's commitments digest are SHA-384. `parinn verify` refuses a tombstone digest of another hash, counted, audited and exit 3.                                                                                          |
| 4   | ✅     | [Every key and signature names its algorithm](phase-4.md)                                                                                                                                                                                                               |
|     | ↳      | Public keys, signatures and key seeds read `ed25519:<hex>`, and a seat certificate and a key event hold a signature list. A refused one is counted as `algorithm_refused`. Result receipts and the key list keep their form until phase 9.                              |
| 5   | ✅     | [ML-DSA-87 is linked into the core](phase-5.md)                                                                                                                                                                                                                         |
|     | ↳      | ml-dsa 0.1.3 is linked into the key crate and ADR-2612081000 is accepted. Unit tests hold it to NIST's ACVP vectors. A debug build needs more than 1 MiB of stack to sign, so its first caller in the core needs a thread sized for it.                                 |
| 6   | 🔳     | [The hybrid requirements are in the SRS](phase-6.md)                                                                                                                                                                                                                    |
| 7   | ✅     | [The recovery key is a composite](phase-7.md)                                                                                                                                                                                                                           |
|     | ↳      | A node mints an Ed25519 and an ML-DSA-87 key as its recovery key, and `minted` commits to both by one `sha384:` digest that names the algorithm set. A classical-only commitment or key store entry is refused, counted as `algorithm_refused`, and says to regenerate. |
| 8   | 🔲     | [Device keys, certificates and key events are hybrid](phase-8.md)                                                                                                                                                                                                       |
| 9   | 🔲     | [Result receipts are hybrid](phase-9.md)                                                                                                                                                                                                                                |
<?/catalog?>

## Acceptance Criteria

- [ ] Every digest of the record is SHA-384 and names its hash
- [ ] Every stored key, signature and key-list line names its algorithm
- [ ] A new node mints a composite recovery key and a hybrid device key
- [ ] A seat certificate, key event or result receipt that lacks either
  signature is refused, counted and audited
- [ ] A store of the old format is refused with a counted, audited error
  that says to regenerate it
- [ ] `@REC-31`, `@PRV-12` and `@PRV-17` stay `@pending` only for steps
  that need seals or rotation (M7)
