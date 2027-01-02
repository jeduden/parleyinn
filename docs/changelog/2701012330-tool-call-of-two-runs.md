---
summary: >-
  A tool call that lines of two runs carry is refused, and so is one
  that an unread line may carry too.
---
# A tool call of two runs is refused

- The MCP server refuses a tool call whose tool-use id lines of two runs
  carry, as it cannot tell which run made it (PRV-14). Before, it served the
  call under the first run if it had not read the other run's line yet.
- Now a call whose line is found while transcripts hold lines not read yet
  has those read at once and waits for that, for at most the 2 s it already
  waited for its own line. If lines are still unread then, it is refused and
  counted under `tool_call_run_ambiguous`. With nothing left to read it waits
  for nothing.
- So while one transcript of a harness session keeps failing to read, each of
  that session's calls is refused. The failed read is audited and counted
  under `live_ingest_failed`.
