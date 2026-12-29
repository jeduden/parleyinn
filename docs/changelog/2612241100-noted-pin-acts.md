---
summary: >-
  The audit log notes each pin act, and counts when the pins could not be
  read after one.
---
# The audit log notes each pin act

- `parinn pin add`, `pin edit`, `pin unpin`, `intent set` and each pin
  `configuration accept` adds now leave an entry in the audit log (I6).
  Before, only their refusals did. The entry names the command and what it
  did, never the pin's text. When the log takes no entry, the command fails
  and names the act, which stands.
- When the pins cannot be read after a pin is added or edited, the command
  still says so and succeeds, and now also counts it under `pins_unread`
  (OPS-01, I6).
