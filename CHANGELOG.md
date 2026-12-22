---
summary: >-
  Release notes and upgrade notes per version, newest first (ENG-23).
---
# Changelog

Every release gets a section here, newest first, with its changes and
its upgrade notes (ENG-23). ParleyInn follows semantic versioning.

## Unreleased

- `parinn purge` takes `--run`, `--writer`, `--before TIME` and
  `--provenance CLASS` as well as `--range`, one scope at a time. A
  scope other than a range leaves the events of kinds a purge keeps,
  and names and counts them; `--before` dates an event by its transcript
  timestamp and says how many it could not date. A purge now records a
  tombstone for each range, and `--json` gives `ranges` and
  `tombstones`. Pin candidates can be purged. SEC-08 and SEC-14 are met;
  ADM-07 in part (room and author come later).
- Each structured log line has `time`, `level` and `msg` at its top
  level; the message is no longer `fields.message`. The new settings key
  `structured_log.destination` (`file`, the default, or `stderr`) sends
  a command's structured log to stderr, except a hook handler's, which
  goes only to `logs/parinn.jsonl` and now logs the handler's failures
  to read a transcript. No repository configuration can set it. OPS-05
  is met.
- Every stored public key, signature and key seed names its signature
  algorithm, as `ed25519:<hex>`, and a seat certificate and a key event
  hold a signature list (ADR-2612061900). A key or signature that names
  none, or one that is not implemented, is refused, and counted as
  `algorithm_refused` by `parinn verify` and at a node's start. Result
  receipts and the key list are unchanged. A store from an earlier build
  is not read: regenerate it.
- A harness session's start and end observations are no longer lost when
  another process keeps the store locked past the hook budget: each is
  held beside the store with no hook order, so it orders nothing, and is
  counted and audited under `hook_order_not_taken`. While one waits to be
  taken into the store, `parinn result-receipt make` signs every result
  `unbound`. A hook handler takes them in for at most half of what is
  left of its hook budget; the rest wait for a later opener.
- The digest a purge's tombstone holds over its events' commitments,
  and the search index's canonical digest, are SHA-384 (REC-31).
  `parinn verify` refuses a tombstone digest of another hash. The store
  encoding changes again, so upgrade as below.
- A `SessionStart` with source `startup`, `resume`, `clear` or `fork`
  now returns a restore block of the qualifying pins, with the recall
  hint once the node's personal
  room has history (INJ-02; the landmark index is not built yet).
- With `restore_block.on_prompt` on, off by default, a prompt returns the
  same block, and the audit log records each injection; an audit log
  that cannot take the entry keeps the block back. INJ-04 is met.
- Each writer's hash chain is SHA-384 and names its hash (REC-31,
  REC-10). `parinn verify` refuses a digest of another hash, and a
  store of an older encoding is refused; both exit 3 and are counted and
  audited, as is a store of a newer schema version (ADM-05). Upgrade
  note: no store is migrated before 1.0.0, so move `~/.parinn` (or
  `$PARINN_HOME`) aside and ingest again.
- `parinn pin list`, `parinn event search` and `parinn event expand`
  whose output is not a terminal no longer refuse: they are recall tools
  (OWN-12). Each writes the envelope and records the recall in the device
  seat's writer. `parinn pin add` and every other principal act still
  need a terminal. A `pin list` cut at the per-call cap goes on with
  `--cursor`. OWN-12's scenario stays `@pending`.
- `parinn doctor --fix` makes a home other OS users can reach
  owner-only, showing each `chmod` before it applies it (ADM-10). It
  changes nothing in a directory that holds no `store.db`, in a home it
  refuses for a symbolic link, another OS user's path or another home
  id, or when it cannot show the change. Plain `parinn doctor` changes no
  mode, and on a loose home now names each change `--fix` would make.
- The restore block after a compaction ends with the recall hint, a
  fixed line naming the `event_search` tool (INJ-01), and is returned
  even when no pin restores. INJ-03, INJ-06 and INJ-09 are met.
- `parinn status --json` shows each setting in force under `settings`,
  a list as its number of entries and any other text than a listed
  choice only as set, and `parinn status` audits and counts each key it
  ignores in a settings layer (ADM-04, SEC-11). The audit entry for an
  ignored repository configuration key now reads
  `repository configuration attempted to loosen <key>`.
- `plugin/build.sh` builds the Claude Code plugin from a release build's
  executables: it registers the seven hooks, each with its timeout, and
  the MCP server, and starts the executable of the platform it runs on
  (ADM-01). No release publishes it yet.
- A transcript path in a directory under `~/.claude/projects` the
  harness has not made yet now resolves within its transcript root
  (SEC-18): Claude Code 2.1.337 fires `SessionStart` before it writes
  the transcript, so each
  harness session in a new worktree no longer audits
  `path_outside_allowed_roots` from its hook handler and MCP server. A
  missing part that climbs (`..`) is still refused, and the MCP server
  resolves each transcript again before each read, so a missing part
  made later as a link out of the roots is refused at its next read.
  The same holds while `~/.claude/projects` itself is not made yet, as
  in a fresh `HOME`: the first `SessionStart` hook and MCP server no
  longer count the refusal, so `parinn doctor` does not fail on it.
- This repository installs the receipt hooks: `.claude/settings.json`
  runs `parinn hook` for `SessionStart`, `PreToolUse`, `PostToolUse`,
  `PostToolUseFailure` (matched to `Bash`) and `SessionEnd`, and
  `.mcp.json` registers `parinn mcp`, each only when `parinn` is on
  `PATH` and outside CI. `mise.lock` locks `parinn` v0.2.0, which the
  Result receipt workflow downloads. docs/ci.md says how an
  agent makes a receipt and re-runs a check `make` names unbound
  (REC-29). REC-27 to REC-29 and ASM-23 to ASM-25 keep their scenarios
  `@pending` until they are written.
- `parinn pin edit PIN TEXT` adds a version to a pin and keeps every
  earlier one, and `parinn pin unpin PIN` unpins it; `PIN` is the
  address `parinn pin add` prints (PIN-04). Both are widening principal
  acts at a terminal, except that unpinning a `verdict` pin is a neutral
  one; a `verdict` pin is not edited. A restore block holds each pin's
  current version.
  `parinn pin list` shows each pin's address and version, and `--json`
  replaces `seq` with `address`, `version` and `versions`.
- `parinn configuration accept` no longer adds a configuration pin's
  declared text again after `parinn pin edit` or `parinn pin unpin`, as
  long as the last acceptance declared that text under the same slot and
  the last pin added with it has the declared pin type and pin priority
  (PIN-01).

## v0.2.0, 5 December 2026

- `parinn hook PreToolUse`, `PostToolUse` and `PostToolUseFailure`,
  matched to `Bash`, record a worktree match before and after each
  planned check's tool call and return at once for any other call,
  writing nothing to the agent (REC-27, §9.1). `parinn hook SessionEnd`
  records a harness session's end observation, and each `SessionStart`
  hook observation and worktree match keeps its worktree digest
  (REC-28). Claude Code 2.1.337 joins the supported releases: each
  assumption's contract check runs on every supported release that
  records its flow (ENG-17), and its recordings back ASM-02 and ASM-23
  to ASM-25 for §9.1's install gate. Upgrade note: install these four
  hooks beside `SessionStart` as §9.1 lists them, and the MCP server,
  which takes each harness session's session binding, for a newly
  recorded planned check's result to bind; without them such a result
  stays a `claim`.
- A result receipt's results are taken from the record of every run
  its node recorded (ENG-42, ENG-44). `plan --checks LIST --script PATH
  --program PATH [--os-user NAME]` prints each check's planned command,
  one Bash tool call; `make` finds each one's calls in those runs, byte
  for byte, each with its tool result's `is_error`, and signs the one
  that stands: bound to the receipt's tree before unbound, a failure
  before a pass, then by writer id and seq. An earlier receipt it
  cannot reuse stops no receipt and counts under
  `result_receipt_not_reused`. Each result holds its name, entry
  digest, whether it passed, its tree, its evidence class and whether
  it was reused, and names no writer or event of the record. Each
  result stays `claim` while its tree is unbound: `make` names each
  one on stderr by its check's name with why, to run again, and never
  prints its command, which `plan` gives, and
  counts it under `result_receipt_unbound`. `make` first ingests every
  transcript, as `parinn ingest --all` does, and reads the record as one
  snapshot; a transcript that fails to ingest, or a hook observation
  not yet in the record, leaves every result unbound. A result binds
  as an `own check` only when exactly one worktree match before its
  call and one after both say `matches` for the receipt's commit and
  tree (REC-27), and the record's structural links show that no other
  tool call of any run in that worktree ran between them, none in the
  background still runs, and no continued subagent is involved
  (REC-28, REC-29); no timestamp orders anything. `check` refuses an own
  check off the receipt's tree, compares an earlier receipt on every
  entry, and counts each refusal and gap in the audit log under
  `result_receipt_refused` and `result_receipt_gap`. Upgrade notes: the
  receipt is format 2, which v0.1.0's `check` cannot read, nor this one
  v0.1.0's receipts; `make --results` is gone; copy
  `templates/result-receipt/check.sh` again, which takes `--checks
  LIST`, `--entry-digest HEX`, `--program PATH` and an optional
  `--os-user NAME` in place of `--results FILE` and `--run COMMAND`.
- This repository checks its own result receipts: `mise.lock` locks
  `parinn` v0.1.0, and the Result receipt workflow runs v0.1.0's
  action on a receipt posted as a pull-request comment. It reports
  beside CI and decides nothing (ADR-2611290100).
- The release preflight prepares its runner to confine the
  end-to-end suite, as CI does (ENG-12).

## v0.1.0, 29 November 2026

The first release.

- `parinn result-receipt plan|make|check`, a first cut (ENG-42,
  ENG-44): `make` signs a result receipt of a commit's check results
  with the node's device key, and `check` checks one with no network
  (test: `plan_make_and_check_run_end_to_end`).
  Every result is a `claim` so far, so every check is a gap. The GitHub
  action `actions/result-receipt` runs `check` from a locked release
  (ENG-43); docs/actions/result-receipt.md is its interface.
- A purge now zeroes each purged transcript line in its transcript
  source's consumed-prefix hash, so the hash confirms no guess at the
  purged bytes, and ingest refuses a line that repeats a purged line's
  `uuid` (SEC-31, REC-07). Upgrade note: the store now keeps each
  line's byte length and what a purge leaves of a purged line, so its
  tables change while its schema version stays 1. No release shipped
  the earlier layout, so nothing is migrated, and the golden home is
  written again in the new one.
- The review reads every agent's run log whatever its run ended with
  (ENG-28): a specialist cut off by its turn budget or deadline is
  consulted, its report what its log states, and never run again. Only
  an agent whose log holds no model call did not run. Whether a
  specialist read its whole diff is decided from the `Read` calls in its
  log: each unread range is a `partial:` gap in `review/gaps.json` and a
  blocking finding, so the gate posts a request for changes; a
  specialist that stated its report and read only part of its diff does
  not count toward a mass failure, so the generalists still run. A line of a
  report that says it is no finding is set aside and listed in
  `review/ignored.json`, counted in the summary and as `ignored=` in the
  run's output; a finding-shaped line that does not read is its own
  blocking finding, an `unreadable:` gap, and discards none of the
  report's other findings. The outcome line is derived from a report's
  lines when the specialist's is missing or contradicts them, and the
  reviewer evaluation grades a report the same way (ENG-32).
- The review's cost cap moved from 40 USD per review to 5 USD per pull
  request, counted over all of its reviews (ENG-28): each review keeps
  what it alone spent in a `review-spend-pr-<N>-a<attempt>` artifact, a
  rerun beside its first attempt's, and the next sums every one and
  passes the sum to `review-run` as the new `--spent-before`; deleting
  the pull request's `review-spend-pr-<N>-a*` artifacts resets its
  budget. The per-run tier
  caps are lower, 0.30 USD for a specialist and 1.50 for a generalist,
  and a run starts only once its tier's cap fits beside what was spent
  and the caps of the runs in flight; a run paid for that left no
  result is charged its tier's cap. A review the cap stopped lists every
  agent it did not run. Two deep generalists, `review-code-deep` and
  `review-spec-deep`, run on Sonnet at medium effort.
- CI now fails on a source, test, feature or configuration file past its
  kind's line limit that the size list
  (`tooling/engineering/oversize.txt`) does not list, and on a listed
  file whose lines are not exactly those listed: a file that grew must
  be split, and one that shrank yet stays past its limit must have its
  listed lines lowered, so a regrowth cannot hide; a listed file that
  fits, or is gone, must leave the size list, so it only shrinks
  (ENG-34). The
  review bundle's finding for a changed file past its limit stays a
  nit. The drift registry, the review workflow check, the review
  workflow and the reviewer evaluation's CLI tests were split under
  their limits, with no change in behaviour; the review workflow's long
  `run:` bodies are scripts under `scripts/`, which the ENG-28 and
  ENG-32 checks read as the steps' own text.
- A specialist of the review reads only its own diff, or its part's,
  and a small context the review bundle writes for it, its class,
  touched ids, dispatch row and the deterministic findings on its
  files, never the whole bundle, which on a large change is too large
  for one read (ENG-28). It reads its diff alone first, then its
  context, and the Rust specialist sends its diff's findings beside that
  second read, so each is stated before its answer (ENG-32).
- CI's gates are defined once, in `scripts/ci-gates.txt`: `ci.yml` runs
  each through `scripts/ci-gate.sh`, a check fails CI when it writes a
  gate's command inline (ENG-27), and `scripts/ci-local.sh` reads the same
  list and runs its fast gates here (`--full` adds the heavy ones),
  coverage floors and drift cases included, before a push.
- A stakeholder comment consents only to the stakeholder paths it names,
  by path, owning pattern or directory (ENG-21).
- Every reviewer component of the layered review, and every other agent
  under `.claude/agents`, is held to evaluation cases, run on the model
  its front matter names by the review of a pull request that changes
  it, weekly against the published scorecard, and on demand on a
  candidate model for a comparison (ENG-32). The `review-eval` tooling
  crate runs them.
- The review of a pull request is run by code, not by an orchestrating
  agent (ENG-28): the `review-run` tooling crate runs every specialist
  the review bundle dispatches, then every dispatched generalist, each
  as its own agent, and writes the review outcome from what they
  answered. The review skill and its evaluation cases are removed.
  A change no rule routes gets one generalist, an agent that did not
  answer runs once more only when its run cost nothing, a charged run
  never runs again and what it stated stands, a generalist is read from
  its whole run log and code decides when its weighing is partial, a
  change to a stakeholder path blocks until a stakeholder comment
  consents (ENG-21), and every review reads the whole diff.
- Redaction now also redacts a secret that a neighbouring match hid from
  a rule's word boundary, such as an AWS access key directly followed by
  a principal's pattern (SEC-08). Its work is bounded by the redaction
  scan limit: a text that reaches it is not written, a marker stands for
  it, and it is counted as `redaction_scan_limited`. Upgrade note: a
  transcript ingested before this change that held such a secret
  redacts differently now, so its next ingest may start a new
  transcript generation; the earlier events stay.
- A pull request that adds a dependency with no license text in its
  source now fails CI (ENG-30). The `license-check` command, run by the
  supply-chain job, checks every crate a release links.
- Upgrade note: the product is now ParleyInn and its executable is
  `parinn`, renamed from `cairn`. The executable, its release assets
  (`parinn-*`, `parinn.spdx.json`), its MCP server name and every
  command's name change, and so do the home (`~/.parinn`), `PARINN_HOME`
  and the other `PARINN_` variables, `parinn:` addresses, the
  `ParleyInn-Room:`, `ParleyInn-Link:` and `ParleyInn-Session:`
  trailers, `.parinn.toml` and `logs/parinn.jsonl`. Scripts and hook
  entries that call `cairn` must call `parinn`. No release shipped under
  the old name, so nothing is migrated.
- Repository bootstrap: the SRS, one pending scenario per requirement,
  CI, a nightly fuzz job and the release pipeline. `parinn version` is
  the only command.
- The invariants I1 to I10 are reworded to the domain model; their
  initial wording is approved in ADR-2610091555.
- I2 trusts user events matched to a prompt, and I3 lets a pin be
  omitted for run ambiguity; approved in ADR-2610112209.
- I10 says rebuilding reproduces derived artifacts' content exactly,
  whatever their storage layout; approved in ADR-2610112004.
- A release-only reusable workflow, `release-build.yml`, attests each
  binary's build provenance (SLSA Build Level 3); the build CI runs
  attests nothing. A release runs only from `main`. The release attaches
  its SBOM, and a last job verifies the published release against each
  signer's exact identity at `refs/heads/main` (ENG-20).
- Every command refuses a home that another OS user owns or can reach,
  or that `home.json` binds to another home id than `PARINN_HOME_ID`
  (SEC-02, SEC-03). The home keeps a hash-chained audit log under
  `audit/` that `parinn verify` checks (OPS-02). New commands: `parinn
  hook`, which fails open and audits, `parinn status`, `parinn doctor`
  and `parinn counter ack` (OPS-03, ENG-04).

### Upgrade notes

- An invariant change is a design change (§1.3), so the release that
  carries this rewording is a new major version. v0.1.0 is the first
  release, so no earlier version upgrades to it.
