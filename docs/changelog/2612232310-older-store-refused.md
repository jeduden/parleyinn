---
summary: >-
  A store of an older schema version is refused and left as it is.
---
# Older stores are refused

- A store of an older schema version is refused, not opened or migrated
  (ADM-05), and left unchanged: `parinn status`, `verify`, `rebuild` and
  `doctor` exit 3 naming it, and any other command that opens it fails.
  Upgrade note: no store is migrated before 1.0.0, so move `~/.parinn` (or
  `$PARINN_HOME`) aside and ingest again. Ingest reads transcripts, so no
  pin or other principal act comes back.
- Every command and hook handler that opens a refused store now audits and
  counts it as `store_format_refused`. Before this release a principal act,
  `parinn doctor` and a hook handler did not.
- `parinn result-receipt make` signs nothing over a refused store. Before
  this release it signed a receipt of gaps over one of another header
  encoding.
