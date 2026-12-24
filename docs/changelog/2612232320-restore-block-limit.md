---
summary: >-
  A restore block over its total limit is audited and counted.
---
# Restore block limit

- A restore block over `restore_block.max_model_tokens` that only its
  pins and fixed lines keep there is returned whole, audited and counted
  as `restore_over_limit` (INJ-07, `@pending`).
