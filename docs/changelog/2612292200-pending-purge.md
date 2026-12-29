---
summary: >-
  `parinn doctor` fails while a purge is pending and names what is left.
---
# A pending purge is named until it finishes

- `parinn doctor` exits 1 while a purge is pending, whatever counters were
  acknowledged (SEC-31). It names each residue by its range or address:
  search index entries, payloads, and the free pages of the store's files.
  `--json` lists them in `purge_residue`.
- `parinn doctor` exits 1 too while the audit log lacks an entry for a
  transcript source whose consumed-prefix hash a purge could not recompute,
  `transcript_source_unaudited` with `--json`.
- The audit log names each residue in an entry of its own, so
  `purge_unfinished` rises once for each. `parinn purge` names them too. The
  command that finishes a pending purge counts what it found first, so a
  purge a kill stopped is counted as well.
- A purge that only waits for the store to be vacuumed is now audited by each
  command that still cannot finish it. Before, only the first one said so.
- The audit log notes a pending purge that finished, as `purge_finished`.
