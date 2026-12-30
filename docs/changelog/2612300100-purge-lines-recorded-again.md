---
summary: >-
  A purge erases every event that holds the same line as one it erases.
---
# A purge erases a line however often it was recorded

- One transcript line can be recorded more than once: a live harness fork
  repeats it, a fork's held line is released before its owner's is read, or
  the transcript is rewritten. `parinn purge`, and a purge under a retention
  policy, now purge each of those events with the one selected, in whichever
  run it was recorded (SEC-31 in part). Before, the others stayed.
- So a purge of a live fork's run also purges, from the run they belong to,
  the lines the fork repeats. Purge a range instead to take fewer lines.
- The events are told by the harness's `uuid`, within one transcript
  directory, and by their content but for the harness session's own fields.
  An event with the same `uuid` and other content stays.
- `--json` counts them in `copies`, and the audit log names each range as a
  copy, as for a recall result.
