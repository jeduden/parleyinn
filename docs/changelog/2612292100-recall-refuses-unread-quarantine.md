---
summary: >-
  Recall refuses every call while the selector of a widening quarantine cannot
  be read, until the principal releases that quarantine.
---
# Recall refuses while a widening quarantine cannot be read

- While the selector of a widening quarantine does not read, no one can tell
  what it covers. Every recall tool, and `parinn event` at a terminal, now
  refuses, names the quarantine's address and is counted under `recall_refused`
  (SEC-12, I5). Before, recall answered as if the quarantine was not there.
- `parinn quarantine release --range <address>` with that address takes the
  quarantine back, and recall answers again.
