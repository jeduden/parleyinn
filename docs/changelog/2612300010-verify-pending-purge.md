---
summary: >-
  `parinn verify` reports a pending purge until nothing of it is left.
---
# Verify reports every pending purge

- `parinn verify` reports a pending purge while any residue is left (ADM-09),
  and names it: search index entries, payloads, of which it lists the first 20,
  and the free pages of the store's files. Before, it said nothing once the
  search index entries were gone. It still exits 0 and counts the purge once per
  verify run.
- `parinn verify --json` lists all the residue in `purge_residue`, as `parinn
  doctor --json` does. `index_residue_ranges` lists the address ranges whose
  search index entries were left unchecked; it was `pending_purges`.
- `parinn verify` exits 1 when the store's list of what a pending purge has left
  cannot be read, and audits and counts that. Before, it named the damaged range
  and exited 0.
