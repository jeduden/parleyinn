---
summary: >-
  An MCP server that cannot read the node as it takes a session binding
  now counts that it binds no repository.
---
# A repository left unbound is counted

- When a running MCP server takes a session binding but cannot read the node,
  it binds no repository for it until an MCP server starts again (LANE-02).
  The counter `repository_bind_failed` now counts that, and the audit log and
  the structured log name it (I6). Before, nothing said so.
