---
n: 1
title: "Proving slice: a pin only a principal creates, a candidate never"
status: "🔲"
result: false
---
# Phase 1: a pin only a principal creates, a candidate never

Requirements. PIN-01 and PIN-02 (both P0) close. The slice also lays the
first thin path through PIN-03 (verbatim text, room, creating address),
which a later phase completes.

BDD coverage decision: `@PIN-01` and `@PIN-02` come off `@pending`.
Their steps bind in `tooling/scenario/tests/bdd/`. No `@S<n>` scenario
applies, as nothing here crosses hosts.

RED. Bind the steps of `@PIN-01` and `@PIN-02` in an isolated
`PARINN_HOME`, then watch them fail against today's build:

- `parinn pin add` records a pin as an operator event only when the
  person runs it, or a widening principal act recorded a configuration's
  digest; a repository's `.parinn.toml` and the MCP tool
  `pin_candidate_propose` yield a qualifying pin count of 0.
- `pin_candidate_propose` stores proposed pin text with provenance
  `assistant` and no pin author, returns a candidate id and says only the
  agent's principal can confirm it; no MCP tool confirms a candidate.
- `parinn pin list` lists the candidate marked untrusted.

GREEN. Add the pin act and the candidate store to the crates that hold
the record and the MCP surface; no new dependency (ENG-18).

Gate. The two scenarios pass under cucumber; the scenario gate, fmt,
clippy and `mdsmith check .` pass.
