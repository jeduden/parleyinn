---
id: ADR-2612240130
title: "A stakeholder ruling settles a review finding by its handle, read from the comments on every review"
status: proposed
summary: >-
  A code owner settles one finding of the review with a pull-request
  comment, `ruling: <handle> accepted|rejected — <reason>`, read by code
  alone under the rule /consent has. The review lists the finding as a
  settled nit and raises no stall on it. Rulings are read again on every
  review and never kept, so the review keeps its outcome as raised and a
  reused one is settled with no agent run. It builds on ADR-2611021000
  and ADR-2612222200.
---
# ADR-2612240130: a stakeholder ruling settles a finding

## Context

ADR-2611021000 made the review track its findings between reviews. A
blocking finding kept three reviews in a row on an unchanged file asks
for a stakeholder ruling, and the review had no way to take one. The
finding came back on every later review, and only an edit to the file or
a merge past the review ended it.

## Decision

1. **One line, by code.** `ruling: <handle> accepted|rejected —
   <reason>`. Accepted lets the finding stand, rejected says it is wrong,
   and both settle it. The comments that count are those `/consent`
   counts: a code owner's, posted through no app, never edited. Two
   rulings in one comment are in no form, so neither is lost unseen.
2. **A handle.** The first twelve hex digits of a hash over the
   finding's identity: its path, ids and consequence. It is stable across
   reviews, and long enough that no file name is searched for that takes
   the handle of a finding already ruled on. The posted review shows it
   before the finding's text, where no agent's text stands.
3. **What an agent raised, alone.** A finding the review raised about
   itself has no handle: an agent that did not run, a leak, a mass
   failure, a stalled agent. The deterministic findings never pass
   through this code.
4. **Read again, never kept.** Each review reads the rulings from the
   comments. It keeps its outcome as raised, `review/raised.json`, so a
   comment's review settles a reused outcome with no agent run, and a
   deleted or edited ruling stops settling.
5. **Full rounds approve.** An interdiff round the rulings leave nothing
   blocking in is not reused: its full round runs (ENG-47).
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

- ENG-37 asks for it, with a scenario step and eight drift cases.
- A ruling on a finding since fixed is counted as naming none.
- A review kept before this lands holds no outcome as raised, so the
  first comment after it runs the agents once more.
- An agent holding a token no app issued could post a ruling, as it
  could a consent (ADR-2612222200).
