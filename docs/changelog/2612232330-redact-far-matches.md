---
summary: >-
  A secret in a very long transcript line is redacted whatever its length.
---
# Long secrets in long lines

- In a transcript line longer than 8 MiB, a match is redacted however far
  apart it starts and ends (SEC-05, SEC-08). Before, one longer than about
  2 MiB could be stored: a JSON web token with a large payload, or what a
  pattern in `redaction.extra_patterns` such as `BEGIN[\s\S]*?END` matches.
- A string longer than 6 MiB in such a line is replaced whole by the redaction
  scan limit's marker when it has more than 262,144 matches, and counted as
  `redaction_scan_limited`.
- Redaction matches through the `regex-automata` crate, the engine under
  `regex`, which it replaces. Patterns keep their syntax.
