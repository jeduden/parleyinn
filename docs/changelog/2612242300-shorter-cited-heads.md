---
summary: >-
  An event cites only the heads no event it had seen already cites, so the
  store grows evenly with the number of runs instead of with its square.
---
# The store grows evenly with the number of runs

- An event no longer cites the newest event of every other writer in its room,
  only those that no event it had seen already cites (REC-10). The rest are
  reached by following the cited heads, so causal order and what `parinn verify`
  detects are unchanged. A record of 2,000 short runs takes about 15 MB instead
  of 584 MB.
- A retention policy dates an event from the first time mark that follows it
  through any chain of cited heads (REC-15).
- Upgrade note: the store's schema version is now 2, and a store of version 1 is
  refused and left unchanged (ADM-05). Move the ParleyInn home aside and ingest
  again. The new home holds what the transcripts still hold; pins, principal
  acts and keys stay in the old one.
