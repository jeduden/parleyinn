---
n: 6
title: "Stable ids: every id resolves and `trace` prints its links"
status: "✅"
result: false
---
# Phase 6: stable ids

An agent with a small context finds everything about a requirement by
its id, and an id that points nowhere fails a gate.

Requirements. No new id. The new check gets its drift case (ENG-27).

GREEN:

- The `every_id_named_in_markdown_resolves` gate, in `engineering`,
  resolves each requirement and ADR id the Markdown names. `plan/` and
  `research/` are history and proposals and are not read. Ids named on
  purpose with no definition stand in a list that only shrinks.
- `engineering`'s `trace` executable prints one requirement's text,
  scenario, bound step definitions, ADRs and plans.

Gate: a dangling id fails the gate and its drift case; `trace` matches
a golden file over a fixture repository, so it does not move with the
checkout's own plans.
