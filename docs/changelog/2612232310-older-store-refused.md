---
summary: >-
  A store of an older schema version is refused and left as it is.
---
# Older stores are refused

- A store of an older schema version is refused, not opened or migrated
  (ADM-05): `parinn status` and `parinn verify` exit 3 naming it, the
  refusal is audited and counted, and the store is left unchanged.
  Upgrade note: no store is migrated before 1.0.0, so move `~/.parinn` (or
  `$PARINN_HOME`) aside and ingest again.
