---
summary: >-
  `parinn backup create` writes a verified copy of the record, with no key.
---
# Backup create

- `parinn backup create DIR` writes the store, its search index, the payloads
  and the audit log with its chain into a new directory, with none of the
  node's keys, and checks the copy as `parinn verify` does (ADM-06). Reading
  a backup back comes later.
