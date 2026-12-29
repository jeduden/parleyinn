---
summary: >-
  A node that cannot start is logged, audited and counted.
---
# A node that cannot start is counted

- When the node cannot start, as when its store cannot be opened or read,
  each command that starts it, such as `parinn ingest`, `parinn mcp`,
  `parinn event` and every verb that writes a principal act, now logs why,
  and audits and counts it under `node_start_failed` (OPS-01, I6). Before,
  the command said why and nothing recorded it.
- A start refused for a stored digest of a hash the store does not record
  is audited and counted under `digest_refused`, as `parinn verify` does
  (REC-31, I6). Before, nothing counted it.
