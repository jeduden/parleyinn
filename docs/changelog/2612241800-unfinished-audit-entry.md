---
summary: >-
  An audit log whose last entry a crash or a full disk cut short takes entries
  again: it continues in a new file and notes what was cut short.
---
# The audit log continues after an entry cut short

- An append to the audit log that a crash or a full disk cut short no longer
  makes every later append fail. The unfinished entry stays as it is, and the
  log continues in its next file. The first entry there notes the unfinished
  one's file, length and SHA-256, counted under `audit_entry_unfinished`
  (OPS-02, I6).
- Until an entry notes it, `parinn doctor` fails and names the file, with
  `--json` under `files_with_unfinished_entry`, and `parinn verify` fails.
- `parinn verify` fails when an unfinished entry was changed after it was noted.
- The files before a new audit log file are flushed to disk before it is
  written.
