---
summary: >-
  A purge erases the recall results that copied what it removes, and its
  prompt commitments.
---
# A purge erases the copies of what it removes

- `parinn purge`, and a purge under a retention policy, now purge each
  recall result that names a purged event, in whichever run it was
  recorded (SEC-31 in part). `--json` counts these in `copies`.
- A purge erases the prompt commitments whose `prompt_id` its lines carry
  and those recorded in its scope or time window, also when no event is
  left to purge. `--json` counts them in `prompt_commitments`. Where no
  ingest has recorded the harness session's main run, only `--before`,
  `--provenance user` or a retention policy for every room reaches them.
- A purge removes each payload file no event references, which a crash can
  leave. `--json` counts them in `unreferenced_payloads`. It keeps them all
  while damage hides which payload an event that stays has, and counts that
  event as unread. A purge that removes one names the backups, which may
  hold what it says.
- `--json` counts the events a purge could not read in `unread`, and the
  new counter `purge_event_unread` rises for each.
- A `parinn purge` that fails before it erases anything is audited, and
  counted under the new counter `purge_failed`.
- The audit log names a copy's range as one, with the scope that selected
  what it copies, and counts what lies in no range. It names the ranges of
  a purge whose last step failed too.
- Ingest refuses, audits and counts a recall result that names a purged
  event, so one still in a transcript does not come back. The new counter
  `recall_result_of_purged_refused` rises for each.
- A time window or a retention policy audits and counts the prompt
  commitments whose time is not recorded, which it cannot date.
- A purge and an ingest take as a recall result only what ParleyInn's own MCP
  server returned. They keep any other event that names a purged one in an
  envelope, such as a shell command's output, a web page or a prompt: it may
  quote or forge the envelope, or hold a copy. The new counter
  `possible_copy_of_purged_kept` rises for each, the audit log gives its
  address, and `parinn purge` lists its range, in `possible_copy_ranges` with
  `--json`, for you to purge.
- An ingest that fails partway keeps and reports what it recorded, and
  names every failure; the audit log names the cause of each, which
  `parinn ingest` counts under the new counter `ingest_failed`. `parinn ingest` says how often it read a transcript
  again because another ingest or a purge went first, in `read_again` with
  `--json`.
- `parinn purge` first finishes a purge that is pending.
- `parinn ingest` no longer fails on a line that carries the `prompt_id`
  of an erased prompt commitment: the line matches no prompt, and is a
  conflict when an earlier line had used that commitment up (PRV-08).
- An ingest records a line together with its prompt match, its completion
  event or its repeat owner, or records neither and tries again (PRV-08,
  REC-28, REC-04). Before, a failure or a crash between the two lost them.
- The audit log says why a purge is pending: a step failed, another
  connection held the store, or an earlier command was cut short.
