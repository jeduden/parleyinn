---
id: ADR-2612232245
title: "Redaction's patterns: the regex-automata crate"
status: accepted
scope: dependencies
summary: >-
  The redaction rule set and the principal's redaction patterns
  (redaction.extra_patterns) match through regex-automata, the engine
  under the regex crate, taken in regex's place: the same syntax and
  matches, each pattern compiled under a size limit, and the automaton a
  long line's patterns are walked over, so a match is found however far
  apart it starts and ends. The stakeholder's choice of 23 December 2026.
---
# ADR-2612232245: Redaction's patterns

## Context

[ADR-2610161200](ADR-2610161200-redaction-regex.md) chose the `regex`
crate. This record replaces it.

SEC-08 requires a maintained, versioned rule set for common secret
formats. The principal adds patterns in its own configuration. Both
apply to every text field, payload and hook input before anything is
written. The text redaction reads is hostile (T1, T2), and so is a
pattern a principal pastes in, so no search may backtrack.

SEC-05 has a transcript line longer than 8 MiB redacted a buffer at a
time. `regex` searches only a text held whole. So a match no buffer held
was missed, and its secret stored, uncounted. A principal's
`BEGIN[\s\S]*?END` more than 2 MiB apart was one; the rule set's own
`jwt` with a payload of several MiB was another.
On 23 December 2026 Jan-Eric (GitHub
`jeduden`), the stakeholder, chose to close that gap by walking the
patterns over the line, with `regex` replaced by the crate it is built
on.

## Decision

| Module           | Purpose                                                                                                                                                          | License           | Maintenance                                                                                              |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------- |
| `regex-automata` | Compiles the redaction rule set and the principal's redaction patterns; finds their matches; gives the automaton the redactor walks over a line too long to hold | MIT OR Apache-2.0 | Active; the rust-lang organisation, in the `regex` repository and released with it, its engine since 1.9 |

The core takes it without default features, with `std`, `unicode`,
`meta`, `hybrid`, `nfa-backtrack`, `dfa-onepass`, `perf-inline` and
`perf-literal`: what `regex` switched on under `std`, `unicode` and
`perf`. `unicode` keeps the classes a principal expects (`\w`, `\d`, case
folding); the rest keeps the fast paths ingest's throughput (NFR-04)
needs. The syntax has no backreferences or look-around past an anchor or
a word boundary, so one search runs in time linear in the text. Finding
every match of a pattern may take several searches over the same text;
in a long line the redaction scan limit bounds them. Each pattern
compiles under a size limit; one past it is refused, audited and
counted, and the rest still apply.

A long line's walk is ParleyInn's own code, for the crate has none. It
steps the crate's automaton, `nfa::thompson::NFA`. Tests over drawn
patterns and texts hold it to what the crate's own search finds.

## Alternatives

- **`regex` beside `regex-automata`.** A fourteenth shipped dependency,
  against
  [ADR-2612221801](ADR-2612221801-thirteen-shipped-dependencies.md)'s
  thirteen, for a wrapper around the same engine.
- **`regex-automata`'s lazy DFA over the line, forwards then
  backwards.** It gives up on a word boundary next to a character
  outside ASCII, and going backwards needs the decoded text on disk
  before it is redacted.
- **`regex-cursor`.** Searches a text in pieces, but calls itself a
  prototype, and is one dependency more.
- **Hold the line whole, or put a marker in place of its strings.** The
  first has no memory bound (SEC-05); the second loses content that
  holds no secret (I1).
- **A matcher of ParleyInn's own, `fancy-regex` or `pcre2`.** As
  ADR-2610161200 weighed them: a parser and compiler to keep correct, or
  exponential time.

## Consequences

- The core's reach test allows `regex-automata`, `regex-syntax`,
  `aho-corasick` and `memchr`, which compile patterns and match text in
  memory. None opens a socket or starts a program.
- Thirteen direct dependencies link into the core, as before.
- `regex-automata` is before 1.0.0: a minor release may change its
  interface, which only the `redaction` crate names.
