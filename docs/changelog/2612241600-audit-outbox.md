---
summary: >-
  A crash no longer loses the audit entry of a principal act: the entry is
  recorded with the act, and the next command writes one still owed.
---
# A crash loses no audit entry of a principal act

- A principal act and the audit entry it owes are now recorded in one
  transaction. When a crash, or an audit log that takes no entry, comes between
  the act and its entry, the next command that takes an act, `parinn ingest` or
  `parinn rebuild` writes the entry, once (OPS-07, I6).
- `parinn doctor` fails while an act is still owed its entry and names each by
  address, whatever counters were acknowledged. With `--json` they are listed
  under `acts_owed_audit_entry`.
- The audit entry of a principal act, or of a purge by one, now names the act's
  address in a field `act`, and is flushed to disk.
