---
summary: >-
  Pins can be edited and unpinned.
---
# Pins can be edited and unpinned

- `parinn pin edit PIN TEXT` adds a version to a pin and keeps every
  earlier one, and `parinn pin unpin PIN` unpins it; `PIN` is the
  address `parinn pin add` prints (PIN-04). Both are widening principal
  acts at a terminal, except that unpinning a `verdict` pin is a neutral
  one; a `verdict` pin is not edited. A restore block holds each pin's
  current version.
  `parinn pin list` shows each pin's address and version, and `--json`
  replaces `seq` with `address`, `version` and `versions`.
