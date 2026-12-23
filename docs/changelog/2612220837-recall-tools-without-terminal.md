---
summary: >-
  Recall tools run without a terminal.
---
# Recall tools run without a terminal

- `parinn pin list`, `parinn event search` and `parinn event expand`
  whose output is not a terminal no longer refuse: they are recall tools
  (OWN-12). Each writes the envelope and records the recall in the device
  seat's writer. `parinn pin add` and every other principal act still
  need a terminal. A `pin list` cut at the per-call cap goes on with
  `--cursor`. OWN-12's scenario stays `@pending`.
