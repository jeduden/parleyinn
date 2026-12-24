---
summary: >-
  A purge erases every copy of what it removes, and its prompt
  commitments.
---
# Purge erases every copy

- `parinn purge`, and a purge under a retention policy, now find the
  copies too (SEC-31 in part). A recall result that names a purged event
  is purged with it, in whichever run it was recorded. So is a payload
  file a crash left behind. `--json` gives `copies`.
- A purge also erases the prompt commitments of the lines it purges and
  those recorded in its scope or time window. `--json` gives `prompts`.
- `parinn ingest` refuses a recall result that names a purged event, so
  a copy still in a transcript does not come back.
- `parinn purge` first finishes a purge that was cut short.
