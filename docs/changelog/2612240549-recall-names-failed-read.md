---
summary: >-
  A recall that cannot read what it needs says what failed, and is logged,
  audited and counted.
---
# A recall that cannot read says what failed

- A recall tool, `parinn event search` and `parinn event expand` now name
  what could not be read: the search index, the quarantine set or the
  record (RCL-04). Before, `event_search` blamed the search index whatever
  failed.
- Each such call is logged with its cause, audited, and counted under
  `recall_refused` (OPS-01, I6). Before, nothing recorded the failure.
- `event_search` still leaves out an event whose trust level or quarantine
  cannot be derived (RCL-06). That is now logged, audited and counted under
  `recall_hit_left_out`, once a search: before, its result was short and
  nothing said so.
- `parinn event` at a terminal now audits and counts what failed as well:
  each failure above, writer labels that cannot be read or assigned, and a
  gap in the record (OPS-01, I6). Before, it recorded none of them.
