---
summary: >-
  A store of an older schema version is refused and left as it is.
---
# Older stores are refused

- A store of an older schema version is refused, not opened or migrated
  (ADM-05), and left unchanged: `parinn status`, `verify`, `rebuild` and
  `doctor` exit 3 naming it, and any other command that opens it fails.
  Upgrade note: no store is migrated before 1.0.0, so move `~/.parinn` (or
  `$PARINN_HOME`) aside and ingest again.
- Every command and hook handler that opens a refused store, of whatever
  version, audits and counts it as `store_format_refused`; a principal act,
  `parinn doctor` and a hook handler did not.
