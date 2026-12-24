---
summary: >-
  `parinn backup create` writes a verified copy of the record, with no key.
---
# Backup create

- `parinn backup create DIR` writes the store, its search index, the payloads
  and the audit log with its chain into a new directory, with none of the
  node's keys, and checks the copy as `parinn verify` does (ADM-06). Other
  commands that write to the store wait while its files are copied, not while
  the payloads are. Reading a backup back comes later.
- A purge erases nothing from a backup, so `parinn purge` lists each backup
  the audit log records, in its text and as `backups` in `--json`, or says
  that the log cannot be read. A `parinn ingest` or `parinn rebuild` that
  purges under a retention policy or finishes a pending purge lists them on
  stderr (SEC-31).
- `parinn backup create` refuses a directory whose path the audit log cannot
  hold as it is, such as one redaction would change, as no purge could list
  it.
