---
summary: >-
  A tool call whose tool-use id lines of two runs carry is refused, and
  so is one whose id a line not read yet may carry too.
---
# A tool call whose tool-use id lines of two runs carry is refused

- The MCP server refuses a tool call whose tool-use id lines of two runs
  carry, as it cannot tell which run made it (PRV-14). Before, it served the
  call under the first run if it had not read the other run's line yet.
- Now a call whose line is found while transcripts hold lines not read yet
  has those read at once and waits for that, within the same 2 s in which it
  waits for its own line. If lines are still unread then, it is refused and
  counted under `tool_call_run_ambiguous`. With nothing left to read it waits
  for nothing.
- So each call of a harness session is refused, after those 2 s, for as long
  as one of these holds:
  - A transcript cannot be read, its tool-use ids cannot be read, or the
    directory of the subagents' transcripts cannot be listed. Each is audited
    and counted under `live_ingest_failed`.
  - A transcript was rewritten and waits for `parinn ingest`, which is audited
    and counted under `transcript_generation_waits`. Run `parinn ingest` to end
    it.
- A directory of subagents' transcripts that cannot be listed was passed over
  in silence before. Now it is audited once until it can be listed again.
