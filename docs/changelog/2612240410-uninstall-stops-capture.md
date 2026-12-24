---
summary: >-
  parinn uninstall stops this node's capture however ParleyInn was
  installed, and shows each change before it makes it; parinn capture on
  turns capture on again.
---
# Uninstall stops capture

- `parinn uninstall` now stops capture (ADM-02): the node's hook handlers and
  MCP servers, those already running included, record none of its runs'
  events, also after a plugin or managed install. Restore blocks still
  return, and recall answers in the scope `room`.
- `parinn uninstall` shows each settings change, and that it turns capture
  off, before it changes anything (I7).
- `parinn capture on`, at a terminal, turns capture on again. Ingest then
  resumes each transcript where it stopped, so it also reads what a harness
  session wrote while capture was off. Until then `parinn verify` exits 3 for
  the transcript of a harness session that ended meanwhile (ADM-09).
- `parinn status` says whether capture is on, and `parinn install` says so
  while it is off.
- While whether capture is on cannot be read, as when the content of a
  tombstone is lost, a hook handler holds nothing and an MCP server that
  starts then ingests nothing, each audited and counted (I6).
