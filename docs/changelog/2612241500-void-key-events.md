---
summary: >-
  parinn verify fails on a key event that breaks the rules of PRV-12, such as
  one whose signature is wrong, and counts it.
---
# Verify names a forged key event

- `parinn verify` now exits 3 and names a void key event recorded after the
  device key's inception: one whose signature is wrong, that names another
  key, that copies the inception, that is of a kind this version never
  records, or that stands outside a device seat (PRV-12, PRV-18). It passed
  such a record before.
- Each such failure is audited and counted as `key_event_void`, also for a node
  identity change event that breaks its rules.
