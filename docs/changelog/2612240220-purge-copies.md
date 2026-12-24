---
summary: >-
  A purge erases the recall results that copied what it removes, and its
  prompt commitments.
---
# A purge erases the copies of what it removes

- `parinn purge`, and a purge under a retention policy, now purge each
  recall result that names a purged event, in whichever run it was
  recorded (SEC-31 in part). `--json` counts these in `copies`.
- A purge erases the prompt commitments its lines carry and those recorded
  in its scope or time window, also when no event is left to purge.
  `--json` counts them in `prompt_commitments`.
- A purge removes each payload file no event names, which a crash can
  leave. `--json` counts them in `unnamed_payloads`.
- `--json` counts the events a purge could not read in `unread`, and the
  new counter `purge_event_unread` holds them.
- The audit log names a copy's range as one, and counts what lies in no
  range.
- Ingest refuses, audits and counts a tool's recall result that names a
  purged event, so one still in a transcript does not come back. A line you
  or the model wrote is never refused for quoting one.
- An ingest that fails partway keeps and reports what it recorded.
- `parinn purge` first finishes a purge that is pending.
- `parinn ingest` no longer fails on a line that carries the prompt id of a
  purged prompt: the line is a conflict (PRV-08).
