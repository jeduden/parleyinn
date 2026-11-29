---
id: ADR-2611290100
title: "The editing node signs a result receipt; an action checks it"
status: accepted
summary: >-
  The node that edits a change also runs the default branch's checks and
  review on each commit, each check as a tool call of the editing run,
  and signs a result receipt with its device key or token key. A GitHub
  action released with parinn checks the receipt with no network, no
  agent and no model credential. The forge's CI still runs first on
  every path a code owner holds, and runs every check and the review
  again after each landing. Whether the author's own receipt may carry
  the review outcome as ENG-21's reviewer other than its author waits
  for the stakeholder's ruling.
---
# ADR-2611290100: The editing node signs a result receipt; an action checks it

## Context

A change in this repository waits on the forge's CI twice. On one
measured round CI and the review took 9 min 51 s there. The same
checks took 4 min 25 s on a fresh build in the ephemeral node where
the agent edited, and 2 min 36 s again. The
[design](../../research/notes/review-attestation/design-options.html)
weighed letting that node check, review and sign. The forge would then
verify the signed record instead of running it again.

On 28 November 2026 the stakeholder chose the design's option 1, one
node. Three conditions came with it. ParleyInn uses it on this
repository. ParleyInn provides it as `parinn` subcommands and a GitHub
action released with them. This repository is to run both from an
earlier release locked in `mise.lock`, which names none yet. The
same day the stakeholder took the recommended answer to each of the
four questions on the
[options page](../../research/notes/review-attestation/open-questions.html).

## Decision

1. The key. The editing node's own key signs: its device key, or on an
   ephemeral node the token key its access token carries, with its
   token certificate in the receipt. SEC-10 does not change. The signed
   bytes open with a fixed domain tag that no principal act, post, pin
   or other receipt carries, so a result receipt never reads as a
   principal act, and the check refuses a receipt without it. The
   default branch lists the device keys that may sign, never one key
   per node, on a path `CODEOWNERS` names, so no pull request adds a
   key without the stakeholder.
2. The concept. The result receipt is a third receipt kind beside the
   head receipt and the purge receipt. For one commit it states the
   own-check results its node recorded, the review outcome as the
   review wrote it, and the digest of the `parinn` release that signed
   it. Each result keeps its LANE-05 evidence class, at most
   `own check`; LANE-05 does not change. Each check runs as a tool call
   of the editing run, so its result is a capture, and each result is
   bound by digest to its entry in the default branch's list of checks,
   so a substituted command never counts (ENG-42).
3. The action. A GitHub action is a third way the CLI ships, to a
   forge (OQ-32), and the way another project adopts the result
   receipt. It is a stable interface: documented inputs, outputs and
   exit statuses under semantic versioning, and a release signed with
   provenance like `parinn`'s (ENG-43). The check script that starts
   one check per tool call is a template each project copies and owns,
   not a component, until the launcher takes the start over under an
   accepted ENG-29 record.
4. The names. `parinn result-receipt plan|make|check`, beside
   `head-receipt make|check`; the node-wide `verify` keeps checking the
   node's own record.

What a pass means. A result receipt that the check accepts (ENG-44)
says that the node holding a listed key signed, with a locked release,
the results its editing run captured for exactly this tree under the
default branch's checks and reviewer definitions. It does not say the
results are true: the author is root where the receipt is signed. Two
things stand around it. The forge's CI runs every check again after
each landing, and a check that contradicts a receipt stops all
receipts until the default branch is green and the issue is closed;
and the review runs again after each landing and opens a forge issue for
each blocking finding the receipt's review outcome did not hold
(ENG-45).

Why the forge's CI still goes first on the paths a code owner
holds. Those paths guide the review and CI themselves. A wrong landing
there changes the code that judges every later change, which a revert
does not undo for the changes judged in between. So every check and
every reviewer runs there on the forge's CI before the landing, as
today (ENG-16).

## The ENG-21 question

ENG-21 asks that every pull request be approved by "a reviewer other
than its author", which may be an AI agent. A result receipt is signed
in the author's own node, so the review outcome it carries is the
author's word on what the review said (design, section 6, rows 6 and 7).
The ruling needed: may such a review outcome, re-decided by the default
branch's decision code over its reports, stand in for the review
gate's own review on the paths no code owner holds, with the review
after landing (ENG-45) as the check on it? Until the stakeholder rules,
ENG-44 counts it as the author's own word, and the review gate runs the
review on the forge's CI as today. The ruling lands in ENG-21 and
ENG-28 and closes this question before plan 2611280904's acceptance
phase.

## Alternatives

- A second ephemeral node that checks and signs, so the signer did not
  write the change. Kept as the design's option 2: it needs a key only
  that node holds and a standing permission to push a second branch.
- Hosted harness sessions that run the reviewers, so the author never
  holds the review's record. Not taken now; it does nothing for the
  checks.
- A second OS user on a machine of the stakeholder's that holds the
  key. Not taken now; no machine of the stakeholder's is online for
  every change.
- A CI attestation signed by an enrolled CI key. Rejected: no CI key
  exists, and the editing node is no CI.

## Consequences

- No new dependency: the Ed25519 and SHA-2 crates already have accepted
  records.
- No B0 component starts a check: the core works out the checks, signs
  and checks, and starts no program (I4, ENG-16).
- The workflow that runs the action reports beside CI and decides
  nothing until the ENG-21 ruling and this record's acceptance.
- The stakeholder accepted this record on 29 November 2026 and left
  the ENG-21 question open until plan 2611280904's phase 7. Until that
  ruling, the Result receipt workflow still decides nothing.
