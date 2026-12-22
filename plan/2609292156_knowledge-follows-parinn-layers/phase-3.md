---
n: 3
title: "The §4.5 decisions as ADR files"
status: "✅"
result: false
---
# Phase 3: the §4.5 decisions as ADR files

Move ADR-01 to ADR-10 out of SRS §4.5, one file each under
`docs/adr/`, keeping their numbers, and render §4.5 as a catalog over
them. ADR-07 links the SQLite driver's dependency ADR instead of
repeating its Module row, which `@ENG-18` would count twice.

RED. `@ENG-26` gains a step: every ADR id cited under `docs/srs` has a
record. It fails while §4.5 holds the decisions itself.

GREEN. Write the ten records, replace §4.5's list with a
`<?catalog?>`, and turn the drift case "the SRS citing an ADR with no
file" from a known gap into a caught one.

Gate: `mdsmith check .` and `@ENG-26` pass.
