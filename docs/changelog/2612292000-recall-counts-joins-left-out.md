---
summary: >-
  A recall by a run now counts each join it passes over, and a join or an ask
  that does not read no longer hides another.
---
# Joins that add no seat are counted by recall too

- Each recall by a run, `stat_list` included, now counts the joins that name no
  ask of this node's principal, or whose seat this node's device key did not
  certify as a run seat, under `recall_join_left_out` (I6). Such a join adds no
  seat, so no answer changes. Before, only a restore block counted them.
- A join of a seat this node's device key did not certify is counted when it
  does not read, and its room is no longer named in a restore block (I8). It no
  longer keeps a recall from answering.
- A principal act whose address does not read is counted once as `join_refused`,
  and no longer keeps a running MCP server from seeing a later ask to join a
  room (LANE-23).
