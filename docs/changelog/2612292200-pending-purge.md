---
summary: >-
  `parinn doctor` fails while a purge is pending and names what is left.
---
# A pending purge is named until it finishes

- `parinn doctor` exits 1 while a purge is pending, whatever counters were
  acknowledged (SEC-31). It names each residue by its range or address:
  search index entries, payloads, and the free pages of the store's files.
  `--json` lists them in `purge_residue`. `purge_unaudited` is true while the
  audit log lacks an entry for a transcript source a purge could not confirm.
- The audit log names each residue in an entry of its own, so
  `purge_unfinished` rises once for each. `parinn purge` names them too.
- A purge that only waits for the store to be vacuumed is now audited by each
  command that still cannot finish it. Before, only the first one said so.
- The audit log notes a pending purge that finished, as `purge_finished`.
