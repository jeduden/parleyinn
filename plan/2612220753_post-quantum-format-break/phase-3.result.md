---
n: 3
title: "Canonical digests are SHA-384"
status: "✅"
result: true
summary: >-
  The search index's canonical digest and a tombstone's commitments
  digest are SHA-384. `parinn verify` refuses a tombstone digest of
  another hash, counted, audited and exit 3.
---
# Phase 3 handoff

`meta` now records `rfc8785+sha384+hmac-sha384/4`, since a tombstone's
content changed. The canonical digest is computed and compared in
memory only, so it is not part of the stored format. No segment digest
exists yet (REC-21); it arrives as a record digest.

SHA-256 uses that stay:

- writer, room and seat ids, and key fingerprints: a later ADR under
  ENG-29 moves them;
- the audit chain (OPS-02), a result receipt's check-entry and file
  digests and the release executable's digest: REC-31 leaves them to
  requirements of their own;
- transcript source digests (the consumed prefix and the source path),
  as the plan's rules say;
- the payload store's file names (HMAC-SHA-256), and the digests of
  configuration layers, repository and worktree identities, the machine
  id and structural field values: none is in the hash chain, a
  commitment, a seal or a canonical digest.

Open for phase 8: the seat certificate digest a certificate record
holds, and the key event digest, are still SHA-256. REC-31 does not name
them, and the plan's list of digests that stay does not either. Phase 8
and plan 2612220757's phase 5 rewrite both objects.
