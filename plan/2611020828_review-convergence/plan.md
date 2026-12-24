---
id: 2611020828
title: "Review convergence: rulings settle, contests are checkable, a fresh reader paraphrases"
status: "🔳"
summary: >-
  Three ideas from google/elephant-goldfish-model, fitted to a review
  run by code (ENG-28). Each review keeps its tracked findings for the
  next review of the pull request. A stakeholder ruling on a tracked
  finding settles it, so later reviews keep it as a nit and never stall
  on it again. An author may contest a finding only by a citation code
  can check, which the generalist weighs on re-review. A comprehension
  specialist paraphrases a changed SRS section, ADR or domain-model
  file and reports what a fresh reader could not follow. Opus designs
  and implements.
model: opus
depends-on: [2610292344, 2610282358]
---
# Review convergence: rulings settle, contests are checkable

## Goal

A re-review of a pull request converges. It never raises again a
finding the stakeholder ruled on. It weighs an author's checkable
contest instead of repeating the finding. A fresh reader restates each
spec change once.

## Context

The source is google/elephant-goldfish-model (EGM). Its
`egm-review-loop` keeps a settled list across rounds. Its
`egm-resolve` accepts a contest only with evidence the reviewer could
read. Its comprehension reviewer paraphrases a design before any
critic reads it. EGM runs these through agents, with a human at each
gate. Here code runs them, and every input from a pull request is
untrusted (I2, ENG-28).

What was searched, and what is reused:

- `review-run`'s [findings module][findings]
  already tracks each kept finding by identity across reviews of one
  pull request, marks it new, still open or resolved, and after three
  reviews in a row, its file unchanged, raises `stalled: needs a
  stakeholder ruling`. Until phase 1 the workflow never passed it
  `--previous`, so in CI none of this ran: phase 1 keeps the file per
  pull request. It has no input for a ruling either: phase 2 adds it.
  The tracking is reused unchanged.
- The finding identity
  ([identity.rs](../../tooling/review-run/src/findings/identity.rs))
  is path, sorted ids and the hash of the normalised consequence. It is
  reused as the key a ruling names, through a short handle derived
  from it.
- The ENG-21 consent parser in [owners.rs][owners]
  already reads a stakeholder's comment by code, never by an agent. A
  ruling is read the same way, from the same identity.
- The domain model's finding ledger (`tooling/finding-ledger`) closes
  recurring themes as fixed, deferred or accepted, citing the text that
  closes them. It governs the model's prose, not a pull request's
  review, so it is not reused; its three closing kinds inform the
  ruling's kinds.
- No reviewer paraphrases today: the `review-spec` specialists and the
  domain-model agents check text against rules, not whether a fresh
  reader can restate it. Phase 3 adds that component under ENG-32.

Not taken from EGM: the synthesizer agent, since ADR-2610300031
rejected an orchestrating agent. Nor a severity per reviewer: only
generalists weigh. Nor a human gate between stages.

[findings]: ../../tooling/review-run/src/findings.rs
[owners]: ../../tooling/review-bundle/src/owners.rs

## Tasks

1. Keep tracked findings between reviews (phase 1): each review
   uploads `review/findings.json` as `review-findings-pr-<number>`;
   the next review fetches the newest one a run of main's review
   workflow uploaded and passes it as `--previous`. An artifact of
   that name from any other run is skipped and counted.
2. A stakeholder ruling settles a finding (phase 2): a comment by the
   stakeholder, `ruling: <handle> accepted|rejected — <reason>`, read
   by code; the posted review and `findings.md` show each finding's
   handle; a later review that keeps a settled finding lists it as a
   nit, never stalled, and it makes no interdiff round. A fixed finding
   that returns is reopened, as today, unless a ruling on it still
   stands (phase-2.md).
3. An author's checkable contest (phase 3): a comment by the author,
   `contest: <handle> — <path>#<symbol>|<ADR id>|<requirement id>`,
   read by code, which checks the citation exists on the head and
   passes the generalist only the handle and the citation, never the
   author's prose. A contest code cannot check is escalated to the
   stakeholder as a nit asking for a ruling.
4. A comprehension specialist (phase 4): dispatched for a change to
   `docs/srs/`, `docs/adr/` or `docs/domain-model/`; it restates the
   changed text in its run log and states as requests what a fresh
   reader could not follow. It lands with its ENG-32 cases.
5. ENG-37 (ENG-28 until it was split) is reworded for tasks 1 to 4 with
   its scenario in the same change as each; an ADR records the decision.

## Execution

| Phase | Model | Gate                                                                                                                            |
| ----- | ----- | ------------------------------------------------------------------------------------------------------------------------------- |
| 1     | opus  | The trusted lookup's tests skip a same-named artifact from another run; the ENG-28 scenario passes and its drift case fails it  |
| 2     | opus  | `review-run` tests settle a finding a ruling names, never stalled; the ENG-37 scenario's new step passes                        |
| 3     | opus  | A contest with a missing citation is escalated; one with a present citation reaches the generalist as handle and citation alone |
| 4     | opus  | The comprehension specialist's ENG-32 cases pass on its model; the bundle dispatches it for an SRS, ADR or model change         |

## Phases

<?catalog
glob:
  - "phase-*.md"
  - "phase-*.result.md"
sort: numeric:n
header: |

  | # | Status | Phase |
  |---|--------|-------|
row-expr: |
  [if result {
    "|  | ↳ | \(summary) |"
  }, if !result {
    "| \(n) | \(status) | [\(title)](phase-\(n).md) |"
  }][0]
footer: |

?>

| #   | Status | Phase                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | ✅     | [Keep each pull request's tracked findings between reviews](phase-1.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
|     | ↳      | ENG-28 now has the review carry the previous review's findings: each review uploads them as review-findings-pr-NUMBER, the next one fetches the newest that a run of main's review workflow uploaded and passes it as --previous, and an artifact of that name from any other run is refused and counted. The ENG-28 scenario step, seven drift cases and ADR-2611021000 land with it; the live check waits for main.                                                                                                                                                                |
| 2   | ✅     | [A stakeholder ruling settles a finding](phase-2.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
|     | ↳      | ENG-37 now has a code owner's comment, `ruling: <handle> accepted — <reason>` or the same with `rejected`, settle the finding it names: the posted review shows each finding handle, a settled finding is a nit, never stalled, and a review with nothing else blocking approves, from a reused review outcome with no agent run. Rulings are read again on every review and never kept, and once each blocking finding is settled the next review is a full round (ENG-47). The scenario steps, thirteen drift cases and ADR-2612240130 land with it; a live ruling waits for main. |
<?/catalog?>

## Acceptance Criteria

- [x] A second review of a pull request in CI reports its findings as
      still open or resolved, read only from an artifact main's review
      workflow uploaded (#327, 24 December 2026: "3 new, 0 still open
      and 6 resolved")
- [ ] A finding the stakeholder ruled on is listed as settled in every
      later review of that pull request and is never stalled
- [x] A finding fixed and then raised again at the same identity is
      reopened, unless a ruling on it still stands
- [ ] A ruling or contest from anyone but its stated author is ignored
      and counted (I6)
- [ ] No author prose from a contest reaches an agent's prompt
- [ ] A comprehension specialist runs on every SRS, ADR or domain-model
      change, with ENG-32 cases that pass on its model
- [ ] ENG-37's text and scenario describe rulings and contests,
      and an ADR records them
