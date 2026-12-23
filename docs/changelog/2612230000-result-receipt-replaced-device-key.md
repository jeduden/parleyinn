---
summary: >-
  result-receipt make after a node identity change, and blocking runs it names.
---
# Result receipts after a device key replacement

- After a node identity change, `parinn result-receipt make` reads the
  runs recorded under the new device key again, though their events
  still read origin `peer`, and counts the tool calls recorded under a
  replaced key against a check; it never takes a result from them, and
  names and counts a check only such a run ran. An
  `unbound` result now names each other run that blocks it, also beside
  a call of the check's own run.
