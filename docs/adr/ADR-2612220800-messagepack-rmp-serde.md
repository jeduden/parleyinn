---
id: ADR-2612220800
title: "The record's encoding: MessagePack through rmp-serde"
status: accepted
scope: dependencies
summary: >-
  The record's MessagePack encoding comes from rmp-serde over serde. The
  record crate accepts only the bytes it would write itself: it decodes,
  encodes again and compares, after refusing floats, extension types,
  unsorted or repeated map keys and numbers past the safe integers. No
  stored format uses it yet.
---
# ADR-2612220800: MessagePack through rmp-serde

## Context

On 4 December 2026 the stakeholder chose MessagePack for the record's
canonical encoding before 1.0.0, subject to this ADR: the typed event
model's bytes are what is stored, hashed and, from M8, sent to peers. If
it is refused, RFC 8785 JSON stays. [Plan
2612220757](../../plan/2612220757_messagepack-record-encoding/plan.md)
carries it out; its first phase links the codec into the core.

A hashed encoding needs one spelling per value. The core opens no
socket and starts no program (I4), so the codec must be computation
alone, and it reads hostile bytes.

## Decision

| Module      | Purpose                                                                                                         | License | Maintenance                                                                                                   |
| ----------- | --------------------------------------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------- |
| `rmp-serde` | Encodes and decodes MessagePack through serde for the record crate's strict codec, in the core executable (I10) | MIT     | 1.3.1, from the msgpack-rust repository; its manifest says it is looking for a maintainer; widely depended on |

The record crate's `message_pack` module is the only user:

- Typed structs are positional arrays, rmp-serde's default. Byte
  fields are `bin`, through the module's own `bytes` helper.
- Decoding walks the bytes first and refuses input past the size or
  depth limit, a float, an extension type, an integer past
  ±(2^53 - 1), text that is not UTF-8, and a map key that is not text,
  repeated or out of order.
- It then decodes, encodes the value again and accepts only identical
  bytes, which refuses a longer header, an absent optional field
  written another way and a struct written as a map.
- Golden vectors pin the bytes, so an upgrade that writes a value
  differently fails a test.

## Evidence

Probes of rmp-serde 1.3 for the post-quantum design, run on 4 December
2026:

- The encoder wrote one typed value 1,000 times as one byte string,
  integers in their shortest form and structs in declaration order.
- The decoder alone accepted 7 of 8 second spellings: a longer integer,
  unordered keys, text where bytes belong, an absent optional field, an
  unknown key, trailing bytes and a longer string header. It refused
  only a repeated key. Decoding, encoding again and comparing refuses
  all seven.
- Without a byte annotation, `Vec<u8>` is written as an array of
  integers.
- Over the golden test store's 61 events, positional MessagePack took
  0.75 times the bytes of today's canonical JSON, and a strict decode of
  a MessagePack profile about 2 µs per event against about 10 µs for
  JSON.

## Alternatives

- **A codec of ParleyInn's own.** A few hundred lines of parser on the
  trust boundary to write and fuzz, when the library's encoder is
  already deterministic for typed values.
- **RFC 8785 JSON, as today.** No new dependency and a published
  standard, but bytes travel as hex, so encoded events are a third larger and
  a post-quantum signature twice its size. The fallback if this ADR
  is refused.
- **`prost` (protobuf).** As small, and faster to decode, but protobuf
  has no canonical form: it accepted six second spellings in the probes,
  wrote a map in 20 orders in 20 runs, and needs a schema compiled
  beside the types.
- **`ciborium` (CBOR).** It writes struct fields in declaration order,
  not CBOR's deterministic order, accepts longer and indefinite-length
  forms, and is as large as MessagePack.
- **`rmpv` for an untyped profile.** A second value model beside the
  typed one, for checks a short walk of the bytes makes.

## Consequences

- The core links `rmp-serde`, `rmp` and `num-traits`, all computation,
  with `serde`, which ADR-2610142221 justifies. The reach test lists
  them. `rmp` holds `unsafe` only in its build without the standard
  library, which the core does not use.
- With `serde`, the direct set linked into `parinn` is twelve, against
  ENG-18's target of thirteen, which leaves room for `ml-dsa`
  (ADR-2612081000).
- If `rmp-serde` stays unmaintained and an advisory lands, the strict
  checks and golden vectors let another encoder replace it with no
  change to the bytes.
- A change to a hashed type's serde attributes is a format change.
