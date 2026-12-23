---
summary: >-
  Structured log lines and the structured_log.destination settings key.
---
# Structured log destination

- Each structured log line has `time`, `level` and `msg` at its top
  level; the message is no longer `fields.message`. The new settings key
  `structured_log.destination` (`file`, the default, or `stderr`) sends
  a command's structured log to stderr, except a hook handler's, which
  goes only to `logs/parinn.jsonl` and now logs the handler's failures
  to read a transcript. No repository configuration can set it. OPS-05
  is met.
