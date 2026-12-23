---
n: 14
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
  in that room's device seat. No restore block holds such a pin.
- The end-to-end test `e2e_room` proves it on the built core.

### Next

- The own-principal join, as the phase lists.
- A node identity change leaves the new device key no device seat in a
  room created before it, so `pin add --room` refuses that room, and
  `pin list` leaves its pins out, until the join without admission of
  OWN-02 ships.
- Room acts are not signed with the seat key yet, as no event is signed
  before seals.
- A pin of a type that does not restore is still a principal act, not the
  room act §9.5 gives it.
