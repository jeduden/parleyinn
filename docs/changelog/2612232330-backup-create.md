---
summary: >-
  `parinn backup create` writes a checked copy of the home's store and audit
  log, with none of its keys.
---
# Backup create

- `parinn backup create DIR` writes the store, its search index and payloads
  included, and the audit log with its chain into a new directory, with none
  of the home's keys, and checks the copy as `parinn verify` checks the home
  (ADM-06). Other commands that write wait while the databases are copied,
  not while most payloads are. `parinn backup restore` reads such a copy.
- Each backup is recorded as a backup event, a structural event in this node's
  device seat that says how many writers and events the copy holds, and never
  where it is (PRV-01). It is recorded once the copy is written, so the copy
  lacks its own. `--json` gives its address as `backup_event`. A backup whose
  event cannot be recorded stays, and the command says so and exits 1.
- A path is shown with nothing a terminal would act on (SEC-06). A digest
  or signature algorithm refused in the copy is counted as `parinn verify`
  counts it.
- A purge erases nothing from a backup, so `parinn purge` lists each backup
  the audit log records, in its text and as `backups` in `--json`, or says
  that the log cannot be read. A `parinn ingest` that purges under a retention
  policy or finishes a pending purge lists them on stderr, as does a
  `parinn rebuild` that finishes one (SEC-31).
- `parinn backup create` refuses a directory whose path the audit log cannot
  hold as it is, such as one redaction would change, as no purge could list
  it.
