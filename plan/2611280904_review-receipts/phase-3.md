---
n: 3
title: "The GitHub action, the first release and its pin"
status: "✅"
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
   Done on 29 November 2026; its verify job passed. The first run
   stopped in preflight, which could not confine the end-to-end suite,
   and the release workflow now prepares its runner as CI does.
3. Its pin: `mise.lock` locks v0.1.0, and the Result receipt workflow
   runs v0.1.0's action, pinned by the sha its tag names. A receipt
   reaches it as a pull-request comment, marked
   `<!-- parinn-result-receipt -->`, with the receipt as JSON in one
   fenced block. The list of checks, the keys in
   `.github/result-receipt-keys.txt` and the locked digest all come
   from `main`. It reports beside CI and decides nothing. Deviation:
   ENG-42 has an ephemeral node sign with its access token's token key
   and the list hold device keys, never one key per node. Token keys
   cannot sign yet, so the first list holds the editing node's own
   device key, which changes with its container. The workflow decides
   nothing, so the deviation holds only until token keys sign. This step
   changes paths `CODEOWNERS` names, so it waits for the stakeholder's
   consent comment.

Gate. This repository's job runs the locked action on a pull request
and reports its receipt.

BDD coverage. None: the scenarios of ENG-42 to ENG-45 stay `@pending`.
