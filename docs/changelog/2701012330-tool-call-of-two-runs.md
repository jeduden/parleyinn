---
summary: >-
  A tool call that lines of two runs carry is refused even when one line is
  not read yet.
---
# A tool call of two runs is refused

- The MCP server refuses a tool call whose tool-use id lines of two runs
  carry, as it cannot tell which run made it (PRV-14). Before, it served the
  call under the first run if it had not read the other run's line yet.
- Now a call whose line is found while transcripts hold lines not read yet
  has those read at once and waits for that, for at most the 2 s it already
  waited for its own line. With nothing left to read it waits for nothing.
