---
n: 2
title: "The first cut: result-receipt plan, make and check"
status: "🔳"
result: false
---
# Phase 2: the first cut of result-receipt plan, make and check

Dog-fooding comes first, so this phase builds the smallest thing that
signs and checks a result receipt in an isolated `PARINN_HOME`, and
says plainly what it does not yet prove. It meets ENG-42 and ENG-44 in
part, so their scenarios stay `@pending`.

What it builds, in the `parinn` crate and its `key` crate:

- A fixed domain tag, `result_receipt`, the kind every result receipt's
  signature names, so no principal act, post, pin or other receipt's
  signature reads as one (ENG-42).
- `parinn result-receipt plan --checks FILE` reads the list of checks
  (one check a line, fields separated by `|`, the name first, the whole
  line's bytes the entry) and prints its digest and each check's entry
  digest. It starts no program.
- `parinn result-receipt make` signs, with the node's device key, the
  commit, its tree, the list's digest, each result bound by digest to
  its entry, the review outcome as the file wrote it, the digest of an
  earlier receipt and the SHA-256 of the running `parinn` executable,
  read of itself. It records no principal act.
- `parinn result-receipt check` holds a receipt to a strict schema
  within 1 MiB, its domain tag, a listed key, a locked executable
  digest, the list of checks, the commit and tree and the earlier
  receipt's digest. It exits 0 with no refusal, 1 with one, 2 on a bad
  command line, and names each refusal and each gap with its reason
  (I6).
- `templates/result-receipt/check.sh`, the check script a project
  copies: one check a call, each call its own tool call of the editing
  run, appending `<name> <exit status>` to the results file.

What it does not yet do, and so what a pass here does not say. ENG-42
and ENG-44 are met in part; each part left is open:

- Every result is a `claim`, read from a results file the check script
  wrote, not a capture bound to the receipt with its tree. So `check`
  accepts a well-formed receipt and reports every check as a gap for
  the forge runner. That is honest and expected, and it is why no
  scenario leaves `@pending`. A result whose tree is `unbound` is
  signed as the rest are: as a `claim`.
- It signs with the device key only: no token key and no token
  certificate, which an ephemeral node needs (ENG-42, ENG-44).
- The review outcome is signed exactly as the file wrote it, but the
  default branch's decision code is not run again over it (ENG-28,
  ENG-44). It counts as the pull-request author's own word, never as a
  reviewer other than its author, until the ENG-21 ruling, so every
  report carries a gap named `review` and the review is never listed as
  answered, whatever the outcome says.
- It signs the digests of the list of checks and the reviewer
  definitions, and `check` holds both to the default branch's files,
  but it does not read the reviewer definitions or run any reviewer.
- It refuses an earlier receipt that is missing, not the one named, or
  that answered an entry of the list on the same tree with another exit
  status; it does not yet compare the other inputs an earlier receipt
  answered.
- It counts each refusal and gap in its report and on stderr, not yet
  in the audit log or as a counter (I6).

RED. Each function has a unit test in the `tests.rs` beside it. The
end-to-end test runs plan, make and check in an isolated home. The
unit test of the receipt changes each byte of the receipt file, which
holds the signed body, one at a time, and no changed receipt both reads
and verifies.
GREEN. They pass, with clippy clean and the architecture and reach
tests holding.

Gate. `parinn` in an isolated `PARINN_HOME` signs the check script's
exit statuses; one changed byte fails.

BDD coverage. None: every scenario of ENG-42 and ENG-44 stays
`@pending` until a result is an `own check` and the rest of the
requirement is met.
