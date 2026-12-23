---
id: ADR-2612221800
title: "The test stack and the core's JSON, with serde linked into the core"
status: accepted
scope: dependencies
summary: >-
  The scenarios run through cucumber-rs.
  serde_json reads and writes JSON in the tooling
  and the core executable. serde derives in the tooling and, for the
  record's MessagePack codec, links into the core.
---
# ADR-2612221800: JSON, and serde in the core

## Context

[ADR-2610142221](ADR-2610142221-json-serde-json.md) accepted cucumber,
serde and serde_json, with serde in the tooling alone and the core on
`serde_json::Value` with no derive. The record's MessagePack codec
([ADR-2612220800](ADR-2612220800-messagepack-rmp-serde.md)) takes typed
values through serde's traits, so `serde` now links into the core
executable. This record supersedes ADR-2610142221.

## Decision

| Module       | Purpose                                                                                                                                             | License           | Maintenance                                        |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- | -------------------------------------------------- |
| `cucumber`   | Runs the Gherkin scenarios under features/, and parses them for the scenario gate through its `gherkin` re-export; tests only                       | MIT OR Apache-2.0 | Active; cucumber-rs organisation, regular releases |
| `serde`      | Derives the strict decoding of the review outcome, the check runs and the finding ledger; in the core, the traits of the record's MessagePack codec | MIT OR Apache-2.0 | Active; the de-facto Rust serialisation framework  |
| `serde_json` | Reads and writes JSON: in the core, the MCP server's messages, event content, the envelope, certificates and key events; in the tooling, its inputs | MIT OR Apache-2.0 | Active; maintained beside serde                    |

`serde_json` in the core is `serde_json::Value` alone. The canonical
encoding (RFC 8785) is the `record` crate's own writer over a `Value`,
since serde_json's output is not canonical: it sorts members by UTF-16
code units and refuses numbers that are not safe integers.

## Alternatives

- **A JSON reader of ParleyInn's own.** Parser code the core must fuzz and
  keep correct, for one dependency saved
  ([ADR-2610102211](ADR-2610102211-mcp-server-in-house.md) weighed
  it).
- **`simd-json` or `sonic-rs`.** Faster, with `unsafe` the core would
  link for speed it does not need.
- **serde's derive in the core for JSON.** It brings the proc-macro
  crates into the core's build for types `Value` serves as well.

## Consequences

- The core's reach test allows `serde_json`, `serde_core`, `itoa`,
  `memchr` and `zmij`. Cargo unifies features across the workspace, so
  its metadata also shows `serde` with its derive, which the tooling
  turns on, and the proc-macro crates; they run at build time only.
- `serde` counts toward ENG-18's target for shipped direct
  dependencies, which
  [ADR-2612221801](ADR-2612221801-thirteen-shipped-dependencies.md)
  sets.
