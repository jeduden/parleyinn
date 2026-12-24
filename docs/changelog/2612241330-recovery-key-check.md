---
summary: >-
  parinn doctor fails, and parinn status says so, when the node's recovery
  key is missing, unreadable or not the one its key event commits to.
---
# A lost or replaced recovery key is noticed

- `parinn doctor` now fails while the recovery key is missing from the key
  store, cannot be read, or does not match the digest the device key's key
  event commits to (OPS-03). Acknowledging the counters does not clear it.
- `parinn status` shows the recovery key's state. With `--json` it is
  `keys.recovery_key` there, and `recovery_key` in `parinn doctor --json`:
  `kept`, `missing`, `mismatched` or `unreadable`, and null before the
  node's first start.
