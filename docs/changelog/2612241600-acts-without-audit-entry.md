---
summary: >-
  parinn doctor fails on, and names, each principal act the audit log lacks
  an entry for.
---
# A principal act missing from the audit log is noticed

- `parinn doctor` now fails while a principal act in the record has no entry in
  the audit log, as when its command was killed between the two, and names each
  such act by its address (OPS-07, I6). `parinn counter ack` acknowledges them.
  With `--json` they are listed under `unnoted_acts`.
- Each audit entry of a principal act or of a purge by one now names the act's
  address in a field `act`. Entries written before this release name none, so
  the first `parinn doctor` after the upgrade names the acts they noted since
  the last acknowledgement: run `parinn counter ack` once.
