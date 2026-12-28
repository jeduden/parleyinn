---
id: ADR-2612240130
title: "A stakeholder ruling settles a review finding by its finding handle, read from the comments on every review"
status: proposed
summary: >-
  A code owner settles one finding of the review with a pull-request
  comment, `ruling: <handle> accepted|rejected — <reason>`, read by code
  alone under the rule /consent has. The review lists the finding as a
  settled nit, never stalled. Rulings are read again on every review and
  never kept, so the review keeps its review outcome as raised, and a
  reused one takes the rulings with no agent run. It builds on
  ADR-2611021000 and ADR-2612222200.
---
# ADR-2612240130: a stakeholder ruling settles a finding

## Context

ADR-2611021000 made the review track its findings between reviews. A
blocking finding kept three reviews in a row on an unchanged file asks
for a stakeholder ruling, and the review had no way to take one. The
finding came back on every later review, and only an edit to the file or
a merge past the review ended it.

## Decision

1. **One line each, by code.** `ruling: <handle> accepted|rejected —
   <reason>`. Accepted lets the finding stand, rejected says it is wrong,
   and both settle it. The comments that count are those `/consent`
   counts: a code owner's, posted through no app, never edited. The
   handle may stand in backticks or brackets, the dash may be any a
   keyboard types, and case does not matter. The last ruling on a finding
   holds. A comment that starts as a ruling may hold several, one a
   line, and each is read by itself. A line of such a comment that
   settles nothing is counted with why: in a comment that does not
   count, in no such form, naming no finding, or replaced by a later one.
2. **A finding handle.** The first sixteen hex digits of a hash over the
   finding's identity: its path, its ids and its whole sentence, less the
   agent named as its source, so two findings that differ only after a
   dash have two handles. It is stable across reviews, and at 64 bits too
   long for an author to search for a file name whose finding takes the
   handle of one already ruled on. The posted review shows it before the
   finding's text, where no agent's text stands.
3. **What an agent raised on the change, alone.** A finding the review
   raised about itself has no handle: an agent that did not run, a leak,
   a mass failure, a stalled agent. Nor has one on a file under
   `review/`, the review's own and no part of the change. The
   deterministic findings never pass through this code.
4. **Read again, never kept.** Each review reads the rulings from the
   comments. It keeps its review outcome as raised, `review/raised.json`,
   so a comment's review applies the rulings to a reused one with no
   agent run, and a deleted or edited ruling stops settling.
5. **Full rounds approve.** An interdiff round the rulings leave nothing
   blocking in is not reused: its full round runs (ENG-47). After a
   review whose blocking findings are all settled, the next is a full
   round at once, so the pull request pays for one round and not two.
6. **No word reaches an agent.** The rulings lie in the runner's
   temporary directory, which every agent is refused, and no output
   repeats a reason.

## Alternatives

- **Keep the rulings with the tracked findings.** A ruling would outlive
  its deleted comment, and the kept file would become a second source.
- **A ruling that ends once its finding is fixed.** It needs the history
  this decision does without. A finding that returns at the same
  identity is the one ruled on.
- **Match a reworded finding.** A looser match could settle a finding
  nobody ruled on. A reworded one gets a new handle and a new ruling.

## Consequences

- ENG-37 and ENG-47 ask for it, with a scenario step and sixteen drift
  cases.
- A ruling is bound to the finding's path and text, not to the diff as a
  consent is (ADR-2612222200). It outlives an edit of the file, until its
  comment is deleted or edited. Neither brings a review, so an approval
  the ruling led to stands until the next one.
- A ruling on a finding since fixed is counted as naming none.
- A review kept before this lands holds no review outcome as raised, so
  the first comment after it runs the agents once more.
- An agent holding a GitHub token no app issued could post a ruling, as
  it could a consent (ADR-2612222200).
