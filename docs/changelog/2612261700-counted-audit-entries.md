---
summary: >-
  One audit entry may stand for many like cases, and its counter rises by their
  number.
---
# Counted audit entries

- An audit entry that stands for many like cases gives their number in `cases`,
  and its counter rises by that number. All of them happened in the second its
  `time` gives, so no case's time is lost (OPS-01, I6).
- `restore_pin_omitted` counts each pin a restore block omits over the pin
  budget. Before, it counted one for each restore block.
