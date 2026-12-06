---
n: 1
title: "Proving slice: a pin only a principal creates, a candidate never"
status: "✅"
result: false
---
# Phase 1: a pin only a principal creates, a candidate never

Requirements. PIN-01 (P0) lands in part. The slice also lays the first thin
path through PIN-03 (verbatim text, room, creating address), which a
later phase completes. Phases 2 and 3 take PIN-02 and the restore.

BDD coverage decision: `@PIN-01` stays `@pending` for two rows; the rest
run in an Examples block tagged `@runs`. Row 2 (a configuration pin,
ADM-04) waits for its phase. Row 4 (the MCP tool) moves to phase 2.
The steps bind in `tooling/scenario/tests/bdd/`. No `@S<n>` scenario
applies, as nothing here crosses hosts.

RED. Bind the steps of `@PIN-01` in an isolated `PARINN_HOME`, then
watch them fail against today's build: `parinn pin add` records a pin as
an operator event only when the person runs it, or a widening principal
act recorded a configuration's digest. A repository's `.parinn.toml` and
a harness skill's call yield a qualifying pin count of 0. `parinn pin
list` lists the pins.

Scope stays safe before restore ships:

- A pin's text over 1,000 characters is refused (PIN-03).
- So is text holding a restore block delimiter (INJ-08).
- The room is the personal one until joins give a seat elsewhere.
- `pin list` runs only at a terminal until lists ride the recall
  envelope (OWN-12).

GREEN. Add the pin event and its act to the crates that hold the record
and the acts; no new dependency (ENG-18).

PIN-01's gate binds every row of its outline, and adds the rows the
requirement names: a pin that a principal's stamp creates, a pin act
refused for a seat without the pin capability, and a pin act refused as
unauthorized under OWN-11 and OWN-12. A harness skill's call of
`parinn pin add` creates no qualifying pin.

Gate. The `@runs` rows of `@PIN-01` pass under cucumber; the scenario gate, fmt,
clippy and `mdsmith check .` pass.
