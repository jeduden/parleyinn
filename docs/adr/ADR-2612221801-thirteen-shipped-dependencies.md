---
id: ADR-2612221801
title: "ENG-18 targets thirteen shipped direct dependencies"
status: accepted
summary: >-
  ENG-18's target for direct dependencies linked into a shipped
  executable rises from ten to thirteen, for rmp-serde, serde and
  ml-dsa. The stakeholder's choice of 22 December 2026.
---
# ADR-2612221801: thirteen shipped direct dependencies

## Context

ENG-18 set a target of ten libraries linked into what ships. All ten
were in use. The MessagePack codec
([ADR-2612220800](ADR-2612220800-messagepack-rmp-serde.md)) adds
`rmp-serde` and `serde`. The post-quantum plan adds `ml-dsa`
([ADR-2612081000](ADR-2612081000-ml-dsa-87-through-ml-dsa.md)).

## Decision

The target is thirteen. The stakeholder chose this on 22 December 2026.
Earlier records that name a target of ten state the target of their
day.

## Alternatives

- **A MessagePack codec of ParleyInn's own.** Keeps ten for the codec,
  with a parser on the trust boundary to write and fuzz, and `ml-dsa`
  would still be the eleventh.
- **RFC 8785 JSON, as before.** No new dependency for the encoding, and
  a second format to support if it changes after 1.0.0.

## Consequences

- With `ml-dsa` linked, the target is full: the next shipped dependency
  needs a record of its own.
