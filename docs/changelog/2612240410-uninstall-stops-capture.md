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
  return. An MCP server still serves each tool call, under no run, so recall
  answers in the scope `room` and not in the scope `run` (PRV-14).
- `parinn uninstall` shows each settings change, and that it turns capture
  off, before it changes anything (I7).
- `parinn capture on`, at a terminal, turns capture on again. Ingest then
  resumes each transcript where it stopped, so it also reads what a harness
  session wrote while capture was off; `parinn ingest --all` reads the
  transcripts of the harness sessions that started or ended meanwhile. It
  needs the device key, so not after `parinn uninstall --remove
  device-key`. Until then `parinn verify` exits 3
  (§9.5) for the transcript of a harness session that ended meanwhile
  (ADM-09).
- `parinn status` says whether capture is on. While it is off, `parinn
  install` says so too, as does a `parinn status` that fails. The audit log
  notes the act that turns capture on too (OPS-07).
- When ParleyInn cannot read whether capture is on, as when the content of a
  tombstone is lost, a hook handler holds nothing, an MCP server that starts
  then ingests nothing, and `parinn install` says so (ADM-02). The counter
  `capture_unread` counts each, and the audit log names it (I6).
- The log names a tool call served under no run, with its tool-use id
  (PRV-14).
