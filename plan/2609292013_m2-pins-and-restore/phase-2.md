---
n: 2
title: "A pin candidate an agent proposes never restores"
status: "✅"
result: false
---
# Phase 2: a pin candidate an agent proposes never restores

Requirements. PIN-02 (P0) closes, and row 4 of PIN-01 (the MCP tool
creates no qualifying pin) runs.

BDD coverage decision: `@PIN-02` comes off `@pending` and binds in
`tooling/scenario/tests/bdd/`. No `@S<n>` scenario applies.

RED. `pin_candidate_propose` stores the text as a pin candidate with
provenance `assistant` and no pin author, returns a candidate id and
says only the agent's principal can confirm it. No MCP tool confirms a
candidate or makes a pin restore. `parinn pin list` shows the candidate
with provenance `assistant`, marked untrusted. The qualifying pin count
stays 0.

GREEN. Add the candidate store and the MCP tool; no new dependency.

Gate. `@PIN-02` passes under cucumber; the scenario gate, fmt, clippy
and `mdsmith check .` pass.
