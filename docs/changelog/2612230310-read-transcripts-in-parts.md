---
summary: >-
  Ingest and live capture read a large transcript in parts.
---
# Large transcripts are read in parts

- `parinn ingest` and live capture read a transcript 64 MiB of whole lines at a
  time instead of holding it whole, so a large one takes far less memory. A
  longer line is still read whole. A transcript rewritten while it is read is
  read again (SEC-05).
