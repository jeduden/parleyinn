---
id: ADR-2611290614
title: "PRV-08's rules for lines no one typed move to PRV-15, word for word"
status: accepted
summary: >-
  ENG-29's record of a change to PRV-08 and to ENG-29's own list. PRV-08
  held 63 lines, past the 50 the srs kind allows a requirement. Its five
  sentences on the lines no one typed at a harness session's input are
  now PRV-15, word for word and in their order, with PRV-08's priority,
  verification and trace, and ENG-29 names PRV-15 as split off from the
  requirements it guards. PRV-08's sentence on the `user` class gains
  three words, naming PRV-15's limits. No line's class or trust changes,
  and no invariant's words do. The security reviewer is the stakeholder,
  `jeduden`.
---
# ADR-2611290614: PRV-08's rules for lines no one typed move to PRV-15

## Context

Plan 2611211544 writes each requirement of the SRS under its own
heading. On 22 November 2026 the stakeholder capped a requirement at 50
lines, from its heading to the next, with the six longer ones listed at
their length until each is split. PRV-08, at 63 lines, is one of them.

PRV-08 says how a transcript line's provenance derives from its
structure. It says when a line is `user`, how a `user` event matches
its prompt commitment and when it may be trusted, and which lines stay
untrusted whatever role they render. I2 cites it twice: for the hook
observations it allows, and for the `user` events matched to a prompt.
So ENG-29 guards it ([ADR-2611152235][guard]). A change to it lands
only with an accepted record of a named human security reviewer's
approval.

[guard]: ADR-2611152235-eng-29-guards-the-closed-paths.md

## Decision

- PRV-15 holds five of PRV-08's sentences, word for word and in their
  order. It follows PRV-14 at the end of §5.2, with PRV-08's fields:
  P0, verified by test, tracing I2. The sentences say:
  - no line of a harness session is `user` until a structural
    observation of its process ancestry is recorded;
  - a transcript line's `harness_meta` is untrusted, and only the
    launcher's is trusted;
  - every `attachment` line is untrusted: `file`, `mcp:<server>` or
    `harness_text`;
  - a subagent's delegated task is untrusted `harness_text`, never
    `user` (OWN-24);
  - so is the input of a harness session whose process descends from a
    run's tool call, which the hook handlers tell from their own process
    ancestry.
- PRV-08 keeps its other eleven sentences: the structural fields, the
  `user` class, the text markers that only lower trust, the prompt
  source, the prompt commitment and its match, the risks a run leaves
  open, the causal-order condition, the match result and what a
  structural event capture derives is trusted for. Ten keep their
  words. The one on the `user` class gains three: a line is `user` only
  when it carries typed text, within PRV-15's limits. A reader who
  follows I2 to PRV-08 for the matched `user` events then reaches the
  lines that are never `user`, and the class is no wider than the two
  requirements made it before. PRV-08 holds 47 lines. All that I2 cites
  it for stays in it, so no invariant's words change.
- ENG-29 names PRV-15 as one split off from the requirements it names.
  A later change to a moved sentence then needs a record, as one to
  PRV-08 does. The review bundle reads that list from main, so this
  change is guarded through PRV-08 and ENG-29, and later ones through
  PRV-15.
- PRV-08's scenario keeps the rows of its sentences, and PRV-15's,
  `@pending`, takes the others. Every row that ran still runs, and
  PRV-15's gains one for a transcript line's `harness_meta`.
- What cites PRV-08 for a moved sentence cites PRV-15. Research notes,
  closed plans and accepted records keep what PRV-08 held when they
  were written. The last item that [ADR-2610112209][invariants] lists
  as PRV-08's, that only the launcher's `harness_meta` is trusted, is
  PRV-15's now.

[invariants]: ADR-2610112209-invariants-after-s1-s3.md

### Security analysis (author)

This is the author's analysis for the security reviewer, not the
review itself. A move opens no path when every sentence arrives intact,
stays guarded, and leaves what cites it true.

| Risk of the move                                   | What answers it                                                           |
| -------------------------------------------------- | ------------------------------------------------------------------------- |
| a sentence's words change on the way               | the lines PRV-15 adds are the lines the diff removes from PRV-08          |
| the three words PRV-08 gains change its rule       | they name PRV-15's limits, which bounded the `user` class before the move |
| a moved sentence leaves ENG-29's guard             | ENG-29 names PRV-15                                                       |
| what I2 cites PRV-08 for moves out                 | the hook observations' trust and the matched `user` events stay in PRV-08 |
| a row that proved a moved sentence stops running   | it runs in PRV-15's block tagged `@runs`                                  |
| a citation sends a reader to the wrong requirement | each citation of a moved sentence cites PRV-15                            |

## Alternatives

- Reword PRV-08 to fit 50 lines. Each new word is a new rule for the
  security reviewer to weigh, where a move adds none.
- Move the text markers and keep the process ancestry in PRV-08. PRV-08
  would hold exactly 50 lines, and two sentences would need new words
  to stand apart. "Any other text marker" means the markers the
  sentence before it names. The nested harness session's sentence
  begins "So MUST", after the delegated task's.
- List PRV-08 at 63 lines for good. The cap exists so that no
  requirement grows as ENG-28's row did.

## Consequences

- A change to PRV-15 needs an accepted record and the stakeholder's
  comment, as one to PRV-08 does.
- PRV-08 and PRV-15 hold 47 and 22 lines. PRV-08's entry leaves the srs
  kind's list in `.mdsmith.yml`, where PRV-12 is the last one listed.
- M1's and M7's scopes list PRV-15 beside PRV-08, since each holds part
  of what M1 left of PRV-08.

## Approval

The stakeholder, `jeduden`, is the named security reviewer ENG-29 asks
for, as ADR-2611152235 records. The approval of this record is the
stakeholder's comment on the pull request that lands it, which the
review holds the change to. It binds to the change in that pull
request, not to a later one, and can be checked apart from this record.
