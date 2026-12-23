---
summary: >-
  Status shows the settings in force.
---
# Status shows the settings in force

- `parinn status --json` shows each setting in force under `settings`,
  a list as its number of entries and any other text than a listed
  choice only as set, and `parinn status` audits and counts each key it
  ignores in a settings layer (ADM-04, SEC-11). The audit entry for an
  ignored repository configuration key now reads
  `repository configuration attempted to loosen <key>`.
