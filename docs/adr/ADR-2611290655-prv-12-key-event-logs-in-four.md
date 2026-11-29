---
id: ADR-2611290655
title: "PRV-12's key event logs in four requirements, word for word"
status: accepted
summary: >-
  ENG-29's record of a change to PRV-12, PRV-13 and ENG-29's own list.
  PRV-12 held 135 lines, past the 50 the srs kind allows a requirement.
  Its sentences are now four requirements, word for word and in their
  order, each with PRV-12's fields: PRV-12 keeps the key event logs,
  PRV-16 holds what counts, PRV-17 the lock and the recovery key, and
  PRV-18 what ParleyInn shows, audits and reports. Each ends with
  PRV-12's I2 security review sentence, and ENG-29 names each. Every
  rule keeps its words. The security reviewer is the stakeholder,
  `jeduden`.
---
# ADR-2611290655: PRV-12's key event logs in four requirements

## Context

Plan 2611211544 writes each requirement of the SRS under its own
heading. On 22 November 2026 the stakeholder capped a requirement at 50
lines, from its heading to the next, with the six longer ones listed at
their length until each is split. PRV-12, at 135 lines, is the last one
listed.

PRV-12 says how a node's device keys, or a token-key-only node's token
keys, form key event logs, as [ADR-2610122234][kel] and
[ADR-2611211400][genesis] decided. It says when a key event, an
inception, a confirm, a choose or a reject counts, when a key's
certificate records count, where the recovery key comes from and how
it leaves the node, and what ParleyInn shows, audits and reports of
each. Its last sentence holds it to a recorded I2 security review
before it ships. ENG-29 marks it for I2 review, so a change to it lands
only with an accepted record of a named human security reviewer's
approval ([ADR-2611152235][guard]).

[kel]: ADR-2610122234-key-event-log.md
[genesis]: ADR-2611211400-key-event-log-genesis-in-m1.md
[guard]: ADR-2611152235-eng-29-guards-the-closed-paths.md

## Decision

- PRV-12 keeps its first ten sentences and its last: the key event
  logs, which key events count, the signature kinds, what a key event
  and a node identity change event carry, the inceptions and the
  genesis log, the rotations, the revocations and the void key events.
  It holds 49 lines. The sentence that voids "a key event that breaks
  these rules" stays after every rule it named.
- PRV-16 holds the next nine: when an inception counts, when a confirm,
  choose or reject counts and what each does, the current key event
  log, a key of this node's own, its certificate records and a
  duplicity, in 43 lines.
- PRV-17 holds the next six: the lock across a home's processes, a key
  store that is locked or unreachable, and the recovery key's custody,
  a token key's included, in 34 lines.
- PRV-18 holds the next four: what ParleyInn shows before a confirm,
  choose, reject or `recovered` takes effect, what it audits and
  counts, what `parinn verify`, `parinn status` and `parinn doctor`
  report, and the Needs you, Catch up and restore-block clauses, in 32
  lines.
- Each part has PRV-12's fields, P0, verified by test and inspection,
  tracing I2, I6 and I10, and ends with PRV-12's last sentence: "This
  requirement MUST pass a recorded I2 security review before it
  ships." It is the only sentence that repeats.
- ENG-29 names PRV-16, PRV-17 and PRV-18 beside PRV-15, each by its
  id: the review reads the ids ENG-29 names, so a range would leave
  PRV-16 and PRV-17 unguarded. This change is guarded through PRV-12,
  PRV-13 and ENG-29, and later ones through the part they change.
- PRV-13's certificate record, and PRV-01's, cite PRV-16, which now
  says when one counts. What else cites PRV-12 for a moved sentence
  cites the part that holds it. Research notes, closed plans and
  accepted records keep what PRV-12 held when they were written.
- PRV-12's scenario splits into four, `@pending`, each with the steps
  of its part's sentences and the I2 review step. PRV-16's copies the
  confirm's signature into a reject or a choose, after the confirm it
  copies. In PRV-12's and PRV-18's, the forging process lacks only the
  device key, as no confirmation key is listed there. PRV-12's gains
  one step, which copies the rotation's signature into a confirm, a
  choose or a reject, so its own scenario checks that every signature
  names its kind. PRV-18's gains one, which shows what a reject
  concerns before it takes effect, and PIN-10's names each reason class
  PRV-18 fixes for a pin a restore block withholds.

### Security analysis (author)

This is the author's analysis for the security reviewer, not the
review itself. A split opens no path when every sentence arrives
intact, means what it meant, stays guarded and still waits on its
review.

| Risk of the split                                         | What answers it                                                 |
| --------------------------------------------------------- | --------------------------------------------------------------- |
| a sentence's words change on the way                      | the parts' lines, three review sentences aside, are PRV-12's    |
| "these rules" names fewer rules                           | the voiding sentence stays in PRV-12, after every rule it named |
| an "each", "such a key" or "Otherwise" loses its referent | each stays in the part of the sentence it follows               |
| a moved sentence leaves ENG-29's guard                    | ENG-29 names PRV-16, PRV-17 and PRV-18, each by its id          |
| a moved sentence ships without an I2 review               | each part ends with PRV-12's review sentence                    |
| a citation sends a reader to the wrong part               | each citation of a moved sentence cites its part                |
| a step that proved a moved sentence is lost               | every step of PRV-12's scenario is in a part's scenario         |

## Alternatives

- Three parts. With a review sentence each, they would need 131 lines
  of text where three requirements hold 129, and no sentence boundary
  that "these rules", "each" and "Otherwise" allow would fit them.
- The review sentence once, in PRV-12, naming its parts. A reader of
  PRV-16 would not see that it waits on a review, and its scenario
  checks the review of its own requirement.
- Move the void key events out of PRV-12. "These rules" would then
  follow none of the rules it voids against, or need new words.
- List PRV-12 at 135 lines for good. The cap exists so that no
  requirement grows as ENG-28's row did.

## Consequences

- A change to PRV-16, PRV-17 or PRV-18 needs an accepted record and
  the stakeholder's comment, as one to PRV-12 does, and each ships only
  after its own I2 security review.
- PRV-12's entry leaves the srs kind's list in `.mdsmith.yml`, and the
  list goes with it: every requirement is held to 50 lines.
- M1's scope lists the parts in part, and M7's the rest of them.

## Approval

The stakeholder, `jeduden`, is the named security reviewer ENG-29 asks
for, as ADR-2611152235 records. The approval of this record is the
stakeholder's comment on the pull request that lands it, which the
review holds the change to. It binds to the change in that pull
request, not to a later one, and can be checked apart from this record.
