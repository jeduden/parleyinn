---
n: 15
title: "A principal creates a room and pins in it"
status: "✅"
result: true
summary: >-
  `parinn room create` creates a room through a new device seat, `parinn
  verify` shows a void create room act, and a pin in a created room
  reaches no restore block; `@LANE-35` stays `@pending`.
---
## Handoff

### Done

- `parinn room create <title>` (§9.5) creates a room through a new device
  seat of the node, refuses without a terminal, and counts each refusal as
  `room_act_refused`.
- `parinn verify` checks each create room act's room id and shows a void
  one, in text and as `void_create_room_acts`.
- `parinn pin add --room` takes a created room; `edit` and `unpin` record
  in this node's device seat in that room. No restore block holds such a
  pin.
- A purge by room or author erases a created room's title and keeps its
  room id and nonce, so `parinn verify` still derives the room (ADM-07).
- The end-to-end test `e2e_room` proves it on the built core.

### Next

- The own-principal join, as the phase lists.
- A node identity change leaves the new device key no device seat in a
  room created before it, so `pin add --room` refuses that room, and
  `pin list` only counts its pins, until the join without admission of
  OWN-02 ships.
- Room acts are not signed with the seat key yet, as no event is signed
  before seals. A join that another node is to count needs that first.
- Adding a pin of a type that does not restore is still a principal act,
  not the room act §9.5 makes it.
- `parinn purge --room` and `parinn quarantine add --room` still record
  their act, and a purge its tombstones, in this node's device seat in its
  personal room, where OWN-02 and LANE-01 name the room acted on: an open
  gap of OWN-02. What reads them reads the personal room alone, so both
  sides change together.
- No milestone lists the rest of LANE-35: branch identity, branch links and
  an agent's `room_create`.
- The domain model makes setting a title a room act of its own, and neither
  it nor LANE-35 says whether a create room act's title is the room's.
