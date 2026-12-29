---
summary: >-
  Ingest and live capture read a large transcript in parts.
---
# Large transcripts are read in parts

- `parinn ingest` and live capture read a transcript 8 MiB of whole lines at a
  time instead of holding it whole, so a large one takes far less memory. A
  longer line is redacted a chunk at a time and streamed to the payload store
  (SEC-05), and a purge hashes a transcript as it reads it. When a transcript
  changes while it is read, ingest starts again from its ingest position.
- When a transcript was rewritten and the record lacks the event of one of its
  lines, ingest fails and names the event (REC-09). Before, it took the event
  for one a purge erased.
