---
summary: >-
  A harness session start returns a restore block.
---
# A harness session start returns a restore block

- A `SessionStart` with source `startup`, `resume`, `clear` or `fork`
  now returns a restore block of the qualifying pins, with the recall
  hint once the node's personal
  room has history (INJ-02; the landmark index is not built yet).
