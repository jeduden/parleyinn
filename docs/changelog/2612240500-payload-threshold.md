---
summary: >-
  `payload.threshold_bytes` holds for every event, and what derives from an
  event is the same wherever its content is kept.
---
# The payload threshold holds for every event

- `payload.threshold_bytes` now decides where the content of every event is
  kept (REC-09). Before, only ingested events kept to it: every other event,
  such as a principal act, a tombstone or a recall event, used 8 KiB whatever
  it was set to.
- `stat_list` now counts a compaction whose transcript line is kept in the
  payload store; before, it left it out (REC-09).
- When the writer labels cannot be read, the recall is refused and says so,
  audited and counted; before, it blamed the search index or took the label
  as never assigned, and nothing was counted (REC-09, RCL-08, I6).
- A `stat_list` recall that cannot read the record is refused, audited and
  counted; before, it left out what it could not read, or was refused and
  nothing was counted (I6).
