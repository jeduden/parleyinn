---
n: 2
title: "The first cut: result-receipt plan, make and check"
status: "🔳"
result: false
---
# Phase 2: the first cut of result-receipt plan, make and check

Dog-fooding comes first, so this phase signs and checks a result
receipt in an isolated `PARINN_HOME` and says what it does not yet
prove. It meets ENG-42 and ENG-44 in part, so their scenarios stay
`@pending`.

Built, in the `parinn` and `key` crates:

- The domain tag `result_receipt`, which every result receipt's
  signature names.
- `plan --checks FILE` prints the list of checks' digest and each
  check's entry digest, starting nothing.
- `make` signs, with the device key, the commit, tree, list digest,
  each result bound to its entry, the review outcome as written, the
  reviewer definitions' digest, an earlier receipt's digest and the
  running executable's digest. It records no principal act.
- `check` holds a receipt to a strict schema within 1 MiB, its domain
  tag, a listed key and executable, the default branch's list and
  reviewer definitions, the commit and tree, and the earlier receipt.
  It exits 0, 1 on a refusal, 2 on a bad command line.
- `templates/result-receipt/check.sh`, one check per tool call.

Not yet met, each part of ENG-42 and ENG-44 still open:

- Results are `claim`s read from a results file, not captures bound
  to the receipt with their tree, so every check is a gap.
- No token key or token certificate.
- The decision code is not run again over the review outcome. It
  counts as the author's own word until the ENG-21 ruling, so every
  report carries a gap named `review`, never an answer.
- An earlier receipt is compared only on entries of the list answered
  on the same tree.
- Refusals and gaps are in the report and on stderr, not the audit
  log or a counter (I6).

RED. Each function has a unit test in its `tests.rs`, and an
end-to-end test runs the three commands. A test changes each byte of
the receipt file, which holds the signed body, and none still verifies.
GREEN. They pass, with clippy clean.

Gate. `parinn` in an isolated `PARINN_HOME` signs the check script's
exit statuses; one changed byte fails.

BDD coverage. None: every scenario stays `@pending`.
