---
summary: >-
  At a terminal, `parinn event search --room` and `parinn event expand` read
  any room this node holds.
---
# Search and expand at a terminal read any room this node holds

- At a terminal, `parinn event search --room ID` searches any room this node
  holds; without `--room` it searches the personal room, as before (VIEW-09 in
  part). `parinn event expand` reads an event in whichever room it lies, by
  every address ParleyInn shows, and goes on there from its cursor (RCL-08).
  Where the output is no terminal, and in the MCP tools, only the rooms they
  served before are read. A node will hold another node's room once
  `parinn backup restore` ships.
- Another node's run held here, a node clone's aside, leaves no residual risk
  open on this node (OWN-22 in part).
