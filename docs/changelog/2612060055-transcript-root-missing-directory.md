---
summary: >-
  Transcript paths not yet made resolve.
---
# Transcript paths not yet made resolve

- A transcript path in a directory under `~/.claude/projects` the
  harness has not made yet now resolves within its transcript root
  (SEC-18): Claude Code 2.1.337 fires `SessionStart` before it writes
  the transcript, so each
  harness session in a new worktree no longer audits
  `path_outside_allowed_roots` from its hook handler and MCP server. A
  missing part that climbs (`..`) is still refused, and the MCP server
  resolves each transcript again before each read, so a missing part
  made later as a link out of the roots is refused at its next read.
  The same holds while `~/.claude/projects` itself is not made yet, as
  in a fresh `HOME`: the first `SessionStart` hook and MCP server no
  longer count the refusal, so `parinn doctor` does not fail on it.
