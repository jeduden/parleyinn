---
id: ADR-2612251200
title: "Each invariant is a rule, then its lists"
status: accepted
summary: >-
  ENG-29's record of a change to the invariants' form and words. I1, I4 and I8
  become a short rule with lists. I5 covers purge beside quarantine, I6 keeps
  the times of counted cases, I9 says failing open excuses no loss, and I10 says
  what determinism and order mean. I2 keeps its words.
---
# ADR-2612251200: each invariant is a rule, then its lists

Accepted on 26 December 2026 by Jan-Eric (GitHub `jeduden`), the named
security reviewer. Asked "Approve this invariants text as security reviewer, and
merge it?", with old and new text side by side, they chose "Approve and merge".
It changes the words of nine invariants, so ENG-29 asks for that approval.

## Context

Two independent reviews of the invariants' text found the same faults. I4 holds
several rules in one paragraph, and I8 holds two. A reader cannot check one rule
without untangling the others. Four agents and two outside models then answered
questions from the text alone, and read some sentences in two ways. An invariant
that cites a requirement is also circular, since every requirement traces to an
invariant.

## Decision

[docs/srs/invariants.md](../srs/invariants.md) states each invariant as a
principle, in shorter sentences. No invariant but I2 cites a requirement.

- **I1** lists its exceptions. ADR-2612251038 records the new one.
- **I2** keeps its words. A change of its own takes it up.
- **I3** says when pins may be left out, and that the restore block names each
  by id and gives their number (PIN-08, INJ-05).
- **I4** lists the boundaries B0 to B3, then what reaches the model, then what
  leaves the machine. It names the launcher as a B1 component (SEC-01, SEC-29).
- **I5** names every path a quarantine closes, not recall alone, and says that
  only a widening quarantine takes a pin or a landmark out of a restore block
  (SEC-12). It gains purge, which erases content from the node's store, names
  each backup it does not reach, and keeps on record what was erased and why
  (ADM-07, SEC-31). Another node gets either one only as a quarantine request or
  an erasure request (PEER-11).
- **I6** gains counted entries, which ADR-2612251038 records. Such an entry also
  gives the times of the first and the last case.
- **I7** splits one sentence in two.
- **I8** separates the home rule from the rule on others' content. It leaves to
  I2 alone what is trusted: I2 already names the stamp, the trust grant and this
  principal's own acts, posts and pins under a device key it certified.
- **I9** gains a sentence, below.
- **I10** says what its deterministic function means: nothing outside the writer
  logs and the key set counts. One writer's log is strictly ordered. Across
  writers, an event follows only what its writer had seen, directly or through
  another event (REC-10, REC-12), and a fixed rule chooses among events with no
  order (LANE-31; OQ-46 is still open on branch links).

I9's sentence is new in meaning. I1 allows no loss through a failure, yet I9
lets the agent carry on when capture fails, and neither said which holds. I9 now
says: "Failing open excuses no loss: an event lost to a failure still breaks I1,
and ParleyInn counts and shows that failure under I6". No requirement changes
with it. Each such loss is a defect to fix.

The [page on what each invariant enables](../invariants-in-practice.md) says
what each one gives its audiences and binds code to. It is not normative.

## Alternatives

- **Name failure as an exception in I1.** Losing events through a defect would
  then no longer break the contract.
- **Split I4 or I8 into new invariants.** Every requirement traces to an
  invariant by number, so new numbers would touch most of the specification for
  no change in meaning.
- **Leave purge to I1's exceptions.** I5 would then offer only quarantine for
  content that must not be kept at all.
- **Put what each invariant enables under it.** Every copy of the invariants
  would grow, and explanation would read as contract.

## Consequences

- The `invariants` kind in `.mdsmith.yml` declares the lists. `CLAUDE.md` and
  `AGENTS.md` may run to 370 lines, and the `lang-rust` agent to 115 lines and
  1400 tokens, to hold them.
- An agent includes a listed invariant through two leaves, such as `i4.text`
  and `i4.items`. One include of `i4` fails the check.
- The other invariants stay one paragraph. An include of a two-paragraph section
  takes only the first, with no error.
- Settings that shape a derived artifact, such as the search index's tokenizer
  and indexing cap (REC-11, §8.3), are not in a writer log today. I10 already
  ruled that out before this change; the requirements must follow in one of
  their own.
- OPS-01's change to counted entries, which ADR-2612251038 names, also records
  the two times.
