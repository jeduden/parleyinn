---
summary: >-
  Tombstone and index digests are SHA-384.
---
# Tombstone and index digests are SHA-384

- The digest a purge's tombstone holds over its events' commitments,
  and the search index's canonical digest, are SHA-384 (REC-31).
  `parinn verify` refuses a tombstone digest of another hash. The store
  encoding changes again, so upgrade as below.
