---
summary: >-
  parinn verify fails on a void key event, such as one whose signature is
  wrong, and counts it.
---
# Verify names a void key event

- `parinn verify` now exits 3 and names a void key event recorded after the
  device key's inception: one whose signature is wrong, that names another
  key, that copies the inception, that is of a kind this version never
  records, or that stands outside a device seat (PRV-12, PRV-18). It passed
  such a key event before.
- Each void key event `parinn verify` finds is audited and counted as
  `key_event_void`. So is a node identity change event that fails its check.
