---
n: 3
title: "The GitHub action, the first release and its pin"
status: "🔳"
result: false
---
# Phase 3: the GitHub action, the first release and its pin

The shortest path to a receipt this repository uses, in three steps.

1. The action lands in the tree the first release tags:
   `actions/result-receipt/action.yml`, documented as a stable
   interface in `docs/actions/result-receipt.md` (ENG-43). It downloads
   the release its caller names, refuses it unless its SHA-256 is the
   locked one and its build provenance was signed by the release build
   on `main`, and runs `parinn result-receipt check`. The release
   build packs the action's directory into an archive and attests it
   with `parinn`'s build provenance; the release lists it in the signed
   checksums and its verify job checks it (ENG-43). The workflows are
   paths `CODEOWNERS` names, so this step waits for the stakeholder's
   consent comment.
2. The first release, v0.1.0, through the release workflow (ENG-20).
3. Its pin: `mise.lock` locks the release, and a job on `main`'s
   review workflow runs the locked action, pinned by commit sha, on
   each pull request's receipt. It reports beside CI and decides
   nothing. This step also changes paths `CODEOWNERS` names, so it
   waits for the stakeholder's consent comment.

Gate. This repository's job runs the locked action on a pull request
and reports its receipt.

BDD coverage. None: the scenarios of ENG-42 to ENG-45 stay `@pending`.
