---
summary: >-
  A purge under a retention policy that a kill cuts short is audited by the
  next command.
---
# A killed retention purge is audited

- A purge under a retention policy records the audit entries it owes in the
  transaction that erases (ADM-07, SEC-22). Where a kill or an audit log that
  takes no entry stops it before it writes them, the next command that takes
  an act, `parinn ingest` or `parinn rebuild` writes each once. Before, such a
  purge left no audit entry and `retention_purged` did not rise.
- Each of these entries names the purge by its number, as in `in purge 7 of the
  store`, so two purges that erased as much under one policy each have theirs.
- `parinn doctor` exits 1 while such a purge owes an entry, whatever counters
  were acknowledged, and names it. `--json` lists the numbers in
  `retention_purges_owed_audit_entry`.
- Upgrade note: the store's table of owed audit entries has new columns. A
  parinn home whose store already has the table must be moved aside, its audit
  log with it, and made anew.
