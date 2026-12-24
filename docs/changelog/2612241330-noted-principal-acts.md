---
summary: >-
  The audit log notes every principal act taken on the node.
---
# The audit log notes every principal act

- `parinn configuration accept`, `parinn risk-acceptance record` and
  `withdraw`, `parinn ingest --path` for a transcript outside the transcript
  roots, and `parinn uninstall` now leave an entry in the audit log, as the
  other principal acts already did (OPS-07, I6). The entry names the command and
  the kind of act, never the act's content.
- When the audit log takes no entry, the command finishes what the act began,
  then fails and names the act, which stands. A purge names its act too.
