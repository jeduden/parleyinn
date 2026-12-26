---
title: "12. Delivery plan"
summary: >-
  Milestone M0 spikes S1–S13 and milestones M1–M9 with their scope and
  exit criteria; what freezes each initial target.
---
# 12. Delivery plan

## 12.1 Milestone M0 — spikes

| Spike | Question                                                                                                                                                                                                                                                                                                              | Resolves                   | Exit criterion                                                                                                                                     |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1    | Exact hook inputs, output handling, and harness timeouts, including subagent compaction                                                                                                                                                                                                                               | ASM-01, 02, 06, 10         | Recorded fixtures for every hook; written contract                                                                                                 |
| S2    | Which SQLite driver (answered for Go; ADR-07 now bundles SQLite through `rusqlite`) meets FTS5, cancellation, WAL concurrency, encryption, and performance needs at 10M events                                                                                                                                        | ADR-07, OQ-03, OQ-04       | Benchmark report and driver decision                                                                                                               |
| S3    | Transcript formats: main, subagent, rewrites, deletion after cleanup                                                                                                                                                                                                                                                  | ASM-03..05, 11..16         | Parser fixtures covering all observed variants                                                                                                     |
| S4    | Plugin distribution on workstations, runner images, and the Agent SDK                                                                                                                                                                                                                                                 | ASM-07, 08, 21             | Working install on each target; the harness session's MCP server keeps its main run's and its subagents' run-seat keys outside the model's context |
| S5    | Claude's success rate writing Lua versus SQL on 30 aggregation tasks (answered: SQL, ADR-04)                                                                                                                                                                                                                          | ADR-04, OQ-10              | Go/no-go on the SQL default                                                                                                                        |
| S6    | Can compaction be deferred via `PreCompact`, and what happens at a full context window                                                                                                                                                                                                                                | ASM-09, OQ-01              | Documented behaviour and recommendation                                                                                                            |
| S7    | Fit of the Rust MCP SDK `rmcp` with HTTP off (stdio, structured content, cancellation)                                                                                                                                                                                                                                | §9.2                       | Decision: SDK or minimal in-house server                                                                                                           |
| S8    | Model-token estimator calibration and baseline measurements for all † targets                                                                                                                                                                                                                                         | §8.4, §7                   | Calibrated estimator; every † target frozen or listed in §12.3                                                                                     |
| S9    | How soon does a running harness flush transcript lines, and how soon does the MCP server watching them ingest each (REC-13, NFR-15), does Claude Code's prompt stay answerable while a `PermissionRequest` hook waits, and does the transcript line of text the launcher carried in match the commitment it recorded? | ASM-17, ASM-18             | Lag measured; VIEW-02's † frozen; held-request behaviour recorded; each line the launcher carried in matched to its recorded commitment (LANE-14)  |
| S10   | Which input interfaces do the Agent SDK, ACP and the Codex app-server give for steer, interrupt and stop, and does the transcript line of text the launcher carries in through each match the commitment it recorded?                                                                                                 | ASM-19                     | Control matrix confirmed per harness adapter; for each, every line the launcher carried in matched to its recorded commitment (LANE-14)            |
| S11   | Can root commit, HEAD, refs, trees and patch-ids be obtained inside the core (no socket, no program start), and at what cost?                                                                                                                                                                                         | ASM-20, the git-reader ADR | Reader decision; LANE-06 cost measured                                                                                                             |
| S12   | Do two writers' closed segments, received in either order, rebuild a search index identical in content, with commitments surviving purge?                                                                                                                                                                             | REC-17, ADM-08, PEER-03    | Plan 2610012322 phase 1's gate passes                                                                                                              |
| S13   | Can a hook handler tell which run a compaction belongs to, with background subagents running?                                                                                                                                                                                                                         | ASM-06, INJ-05             | Answered: no; the rule INJ-05 follows                                                                                                              |

## 12.2 Milestones

Existing milestone ids stay stable; M7 to M9 follow M6. Execution order
puts experience before sync: M1, the sandbox slice, M2, M3, M7, M4, M5, M8, M9.
The ENG-29 review gates M7 and M8. v1.0 ships the milestones before M8 (§11.2),
as ruled on OQ-30; M8's rows belong to the release that includes peers.
What the room view ships stays open there, so M7's priorities stay
provisional.

Rows in M1 to M3 need widening acts before M7: ADM-04 (changed) and
SEC-12 in M1, PIN-10 in M2, and ADM-06's backup restore in M3. M1 therefore
delivers the minimal part of OWN-11 and OWN-12: the three principal-act
classes (cut, neutral, widening), and widening acts made only through
the CLI at a terminal, with OWN-22's precondition applied (the run's
sandbox state and a risk acceptance made there). No sandbox state is recorded
until the sandbox slice (below) ships what ADR-2612221930 accepts. So under M1
to M5 alone every run counts as unsandboxed, as OWN-22 says, and each widening
act waits for the risk acceptance the node's principal records at the
controlling terminal. The other principal surfaces (OWN-02) and presence proofs
stay in M7, which completes OWN-11 and OWN-12.

LANE-02 in M1's scope lands in part: M1 reads and records the repository
identity and binds each local worktree without deriving an identity from its
path. Its branch-link and room-state effects, and its complete rebinding
scenario across the room model, remain `@pending` for M7. The room model in M7's
scope includes that remainder. In M5's scope, “NFR-04 met” names M5's completion
condition: M1 measured the target and did not meet it.

On the stakeholder's choice of 29 November 2026 in plan 2611280904's project
thread, for that plan's phase 10, REC-27 is pulled forward into M1 with ENG-42,
ENG-44 and LANE-05's clause on a planned check's result, so that result can be
bound to its tree as an own check; REC-20's worktree checkpoints stay in M7.
REC-27's scenario leaves `@pending` only once recordings on a supported Claude
Code release show that a
`PreToolUse`, `PostToolUse` or `PostToolUseFailure` hook answering with no
output and exit 0 puts nothing where the model reads it, that
`PostToolUseFailure` fires for a failed call, and that each of these hooks'
harness timeouts is its own (ASM-02, ASM-10). NFR-01's target for these hooks
is benchmarked with REC-27, ahead of the rest of NFR-01 in M7.
Plan 2609292012 (M1) closed without these rows. Plan 2611280904's phases 10
and 11 carry them, and M1 below counts as done only once they close.
On the stakeholder's choice of 1 December 2026, REC-28 and REC-29 join it, so a
planned check run again once the agent's other work is done binds; their
scenarios, and REC-27's rows they bind, leave `@pending` only once recordings
back ASM-23 to ASM-25, the `SessionEnd` hook's empty answer among them
(ADR-2612031005).

### M1 — Record and recall

- Scope: REC P0 but REC-02 in part (its restore-block step waits for M2), PRV P0
  but PRV-09, with PRV-01, PRV-02, PRV-04..06, PRV-08 and PRV-15 in part
  (PRV-09's refusal of a backup restore's events waits for M3 and its refusal of
  a peer's for M8; for the others, the rows that need a signed sandbox state wait
  for the sandbox slice, those that need a room or the launcher for M7, and
  PRV-02's rows that need another node's
  key for M8), RCL P0, MEM-01, SEC-01..08, SEC-10 in part (keys kept on the
  node; the backup, at-rest key and launch clauses wait for M3, M5 and M7),
  SEC-08 in part (its `parinn purge --run` row waits for ADM-07's run scope in
  M3), SEC-05 whole (its transcript rows, with windowed ingest, included),
  SEC-12 in part (quarantine by selector; its flag row
  waits for PRV-07 in M5), SEC-15..18 (SEC-17 in part: the recorded review and
  the release gate wait for M5), OPS-01..03, OPS-07, ADM-04, ADM-05 in part (versioned
  segments and store, an older or newer version refused; the migrations that
  start at 1.0.0 come with ADM-05 changed in M3), ADM-09 in part (its landmark
  row waits for LMK-01 in M3), ADM-11, ENG P0 gates but ENG-23 in part
  (semantic versions, a changelog and upgrade notes naming each change made in
  place; its migration tests from 1.0.0 on wait for M5) and ENG-29 in part (the
  ADR gate on a change to an invariant or an I2-review row; its clause on
  building B1 to B3 components past a prototype waits for M7), with ENG-06 in
  part (migration kills wait for M3), NFR-03, NFR-04 and NFR-05 in part
  (benchmarked and gated
  by ENG-15; NFR-04's target and NFR-05's target on the reference hardware wait
  for M5) and ENG-15 in part (NFR-01 waits for M7 but for REC-27's hooks,
  NFR-05's target for M5) and ENG-22 in part (every statement citing a passing
  test waits for M5); 2.0 adds
  REC-06 changed, REC-09 changed, REC-10 changed, REC-17, REC-19 in part (the
  seat `parinn ingest` starts, holding a run's events until its MCP server holds
  its run-seat key, closing segments, and `parinn verify`'s report of a chain
  ended without a closed segment) with REC-22 in part (VIEW-04's freshness mark,
  and its ingest position surfaced, wait for VIEW-04), REC-24 in part (the node
  identity change event with its chain head, and origin `peer` after it; the
  managed-policy confirm step waits for M7), PRV-01 changed, PRV-02 changed,
  LANE-01 in part (routing to personal-room and device seats; joins wait for M2
  and M7), LANE-02 in part (its remainder waits for M7, below), LANE-16 in part
  (the owner's device seat with every capability, and the contributor role of a
  run's seat in its personal room, in a room it created and in one it joined at
  its principal's ask), RCL-05 changed, RCL-08, ADM-04 changed, ADM-13 in part
  (the core writes no git repository; install, the commit hook and the launcher
  wait for M2 and M7), SEC-19 in part (the register's check of the core's
  components; B1 to B3 reach waits for M7), SEC-22, CON changes, OWN-01 (its
  clauses on other principals' text apply once their requirements ship); OWN-11
  and OWN-12 in part (principal-act classes and widening acts only through the
  CLI at a terminal) with OWN-22's precondition; LANE-23 in part (how a seat id
  derives); LANE-31 in part (the rule for two branch links naming one branch);
  SEC-27 in part (the new seat and writer a key minted in place of a seat's key
  starts); 2.7 adds PRV-11; 3.0 adds PRV-13 in part (arrival events wait for
  backup restore in M3, peers in M8 and bundles in M9, a feed bundle's in M5)
  and PRV-12 and PRV-16..18 in part (their Needs you, Catch up and restore-block
  clauses wait for VIEW-05, VIEW-08 and PIN-10, backup restore for M3, token
  keys for M8, confirmation
  from another device for PRV-10, and rotation, recovery, their confirms, choose
  and reject, their surfacing and authenticator-supplied recovery keys for M7,
  ADR-2611211400); on the stakeholder's decision of 14 October 2026, ADM-07 in
  part (`parinn purge --range`; its other scopes, SEC-31 and seal rewrites stay
  in M3); on the stakeholder's choice of 29 November 2026 (plan 2611280904),
  REC-27, ENG-42, ENG-44 in part (a receipt checked through a token certificate
  waits for token keys in M8) and LANE-05 in part (its clause on a planned
  check's result) with NFR-01's target for REC-27's hooks; on the
  stakeholder's choice of 1 December 2026 (ADR-2612031005), REC-28, REC-29 and
  REC-02's parent link naming its parent's tool call, with NFR-01's target for
  the `SessionEnd` hook
- Exit criteria: Recall ≥ 95% at 1–3 compactions, measured without a model as
  §11.1's exception says; `verify` proves completeness; quarantine effective; CI
  gates green; two writers' logs rebuild one search index identical in content
  in either order (S12); a purged event leaves no value that confirms it but
  what REC-04 keeps of a purged line (its position, its length and the harness's
  `uuid`), OQ-57's gaps aside

### M2 — Pins and restore

- Scope: PIN P0, INJ P0, REC-02's restore-block step, ADM-01..03, ADM-10,
  ADM-17, SEC-11; 2.0 adds PIN-03 changed, PIN-10, LANE-20 in part
  (`parinn intent set`, for PIN-06; the rest comes in M5), LANE-23 in part (the
  own-principal join: a run's join its principal asks for at the CLI,
  `parinn run join`, and a subagent's under its parent's; until the rest of
  LANE-23 ships, a join request made without that ask is refused, audited and
  counted), LANE-35 in part (a principal's create room at the CLI,
  `parinn room create`, for that join)
- Exit criteria: Constraint survival target met; golden tests stable;
  install/uninstall round-trip exact; after a branch switch and a compaction, a
  restore block contains every qualifying pin (PIN-10) of every room the run has
  had a seat in during the run, its personal room included, word for word,
  naming by id each pin left out, with their count

### The sandbox slice — a node beside its agent in any sandbox

The slice's place in the order is the stakeholder's planning decision of
14 December 2026, in force now. ADR-2612221930 is accepted (ENG-29) and
OWN-22 and PRV-08 carry it. A state loosens nothing before PRV-10.

- Plans: 2612141057 (the node beside its agent in a sandbox, and how its record
  leaves) and 2610031222 (the sandbox contract and probe), after M1 and ahead
  of M2's remaining phases (the plugin bundle, ADM-10's doctor and PIN-04),
  which do not gate it; M2 continues beside it. The slice carries no milestone
  number; ids stay stable.
- First step: a review in a sandbox, recorded in the sandbox's home. It needs
  none of the pulled-forward requirements below. Binding its results to their
  tree waits for plan 2611280904's phases 10 and 11, which also close M1.
- Scope: OQ-40's sandbox part, as ADR-2612221930 accepts it (ENG-29): the
  signing and verification of a sandbox state (OWN-22), the signed-state rows M1
  left (PRV-01, PRV-02, PRV-04..06, PRV-08 and PRV-15 in part), and the
  conformance probe over at least two sandbox technologies. ParleyInn runs and
  records in any sandbox with none of it; the ADR keeps the launcher (M7)
  optional.
- Open: how the record leaves a sandbox. Plan 2612141057 names SEC-26's export,
  REC-23's import (P2, M9's), the foreign-room model (M7's) and PEER-10's
  refusal of a forking chain (M8's) as pulled forward, each only on the
  stakeholder's decision and its own ENG-29 decision record; until then they stay
  where this section puts them.
- Exit criteria: the probe reports each of R1 to R8 as blocked or open in two
  technologies, reproducibly; an unsandboxed run is still recorded; every
  surface shows each run's sandbox state

### M3 — Landmarks and lifecycle

- Scope: LMK P0, ADM-06..08, SEC-14; 2.0 adds ADM-02 changed, ADM-05 changed,
  ADM-06 changed, ADM-07 changed, ADM-08 changed, ADM-14, REC-21, REC-25,
  SEC-31, ADM-09's landmark row, PRV-09's refusal of a backup restore's events,
  ENG-06's migration kills, SEC-08's `parinn purge --run` row, PEER-10 in part
  (the local scan: `parinn verify` and a backup restore refuse the later head's
  segment at a second event at one (writer, seq) and report `refused`)
- Exit criteria: Recall target met at 10 compactions; landmark index bound
  verified (LMK-05); rebuild identical in content

### M4 — Kernel

- Scope: CMP P1
- Exit criteria: Aggregation over histories of 10M model tokens without prompt
  growth; limits enforced

### M5 — Hardening and evaluation

- Scope: Remaining P1 (PRV-07, PIN-05 (no pin candidates while any run on the
  node leaves R3 or R8 open, OQ-40), PIN-09, REC-14..15, SEC-09, SEC-13,
  OPS-04..05, ADM-12, ENG-13, ENG-25, MEM-02), NFR-04 met and NFR-05's target on
  the reference hardware, an ingest of a resumed source whose cost is linear in
  what is new, SEC-26 in part (the trusted-only export as a widening principal
  act with its review step), SEC-12's flag row (with PRV-07), SEC-17's recorded
  review and release
  gate, the rest of ENG-22, ENG-23's migration tests, ENG-15's NFR-05 target on
  the reference hardware, full §11, external review, pilot; 2.0 adds the
  remaining P1 rows of the 2.0 change, LANE-20 included, but not LANE-17,
  LANE-19, LANE-21, VIEW-20 and VIEW-21, which need the room view, results or
  worktree checkpoints and come in M7 (a planned check's result, bound by
  REC-27's worktree matches, excepted: it comes in M1); the review feed,
  LANE-37..41 (LANE-39, P2, with it), and what it needs of later milestones:
  SEC-26 in part (the publish-only rule set, and the signed manifest and chained
  headers a feed bundle takes), PEER-11 in part (a principal's application of an
  erasure or quarantine request a feed bundle carries), PEER-10 in part (a feed
  bundle import's refusal of a forking chain), and PRV-02's, PRV-09's and
  PRV-13's (arrival event) rows as they apply to a feed bundle's events. A review
  seat's post reaches a work room's agent only by its recall until OWN-08's
  endorsement ships in M8
- Exit criteria: Definition of done (§11.2); §11.2 pilot: two weeks of many
  concurrent agents; on one OS user, a review feed carries a work room's file
  changes and tool output as a file into a review room of the same principal and
  one of another principal; no recall in a review room returns the work room's
  reasoning or conversation, save recalled text copied into a file change or tool
  output; a review seat's post reaches a work room's agent only enveloped, by its
  recall; a purge of a fed event removes it from every review room home of the
  same principal that the purging node can write, and sends the other principal
  an erasure request that principal applies; a cut ends the feed

### M6 — Extensions

- Scope: P2 items, subject to separate proposals
- Exit criteria: —

### M7 — Standalone room view

- Scope: VIEW-01..12, the rest of REC-22 (its freshness mark and surfaced ingest
  position, with VIEW-04), VIEW-14..18, VIEW-20, VIEW-21, OWN P1 rows but
  OWN-01, including OWN-21 and the rest of OWN-11 and OWN-12 (principal surfaces
  and presence proofs), LANE-03..06 (the rest of LANE-05), LANE-13, LANE-14, the
  rest of LANE-16 (the other roles and capabilities room acts are checked
  against, beside admission and the add), LANE-17, LANE-19, LANE-21, the room
  model's LANE-23..33 (the rest of LANE-23 and LANE-31) and the rest of LANE-02
  (its branch-link and room-state effects and its rebinding scenario), VIEW-22,
  OWN-29 and SEC-32, PRV-10 (seats grouped by principal through the principal
  key → device key [→ token key] → seat key chain), REC-18, the rest of REC-19,
  REC-20, the rest of REC-24 (a confirm counting under PRV-16 that names the
  inception, until which origin stays `peer`), the rest of PRV-12 and PRV-16..18
  (rotation, recovery, confirm, choose and reject), RCL-09, INJ-10, SEC-20,
  SEC-21, SEC-23, SEC-27, SEC-29, ADM-15, ADM-16, OPS-06, NFR-01 but REC-27's
  hooks and the `SessionEnd` hook (with ENG-15's NFR-01 benchmark), NFR-09,
  NFR-15, ENG-12, ENG-16 changed, ENG-29's clause on building B1 to B3
  components past a prototype, the rest of SEC-19 (B1 to B3 reach, and a feature
  that reaches off the machine through a tool the principal runs outside
  ParleyInn), the rest of PRV-01, PRV-04..06, PRV-08 and PRV-15, and PRV-02's
  rows that need a room or the launcher, PEER-10 in part
  (the `equivocated` mark and `parinn fork choose`, once the seals of REC-18
  make a copy's events attributable); S9, S10, S11
- Exit criteria: With all but loopback denied, two harnesses' runs on separate
  worktrees show together in the room view with their branches' results and
  evidence; NFR-01 is met with the room view open and ten harnesses writing; the
  recorded-weekend fixture passes catch-up, search-to-replay and room verify
  through the CLI alone as well as the room view, showing for each room with
  activity since the starting point what changed, what needs the principal and
  the available next action, with exact event addresses and honest capture and
  sync gaps; a held request is answered at the harness's own prompt, a
  personal-room pin added and unpinned with `parinn pin add` and
  `parinn pin unpin`, and a room marked ready, with only the core installed, and
  the same answer at the harness prompt clears the held request while the room
  view shows it; a managed-policy rollout on a runner image shows B1 disabled; a
  two-week pilot of many concurrent agents with the room view in daily use;
  §11.1 gains "what did my agent do, answered from Catch up alone"; the
  stakeholder signs off

### M8 — Peer network

- Scope: PRV-09's refusal of a peer's events, PRV-02's rows that need another
  node's key, PEER-01..07, PEER-09..11 (PEER-10 between peers, marking
  `equivocated` once both events are sealed), PEER-13, PEER-14, PIN-11, OWN-17, RCL-10,
  RCL-11, LANE-09, LANE-10, LANE-12, OWN-08, SEC-24, SEC-25, SEC-30 and sync for
  token-key-only nodes; REC-18 rises to P0
- Exit criteria: PEER-14's generated histories pass on a simulated network
  before two real nodes sync; two partitioned peers keep working and converge to
  room state and a search index identical in content, apart from each event's
  trust level and origin (PEER-03), concurrent branch links naming one branch
  included; an ephemeral token-key-only node with a shallow clone, started while
  its issuing peer is offline, keeps the repository identity, certifies its seat
  keys through its token key and delivers to another peer; when such a node is
  removed before delivering, its undelivered tail is shown as a missing range
  after the last received seq; a refused segment is audited and recorded as
  REC-21 says; another principal's pin reaching the restore block of the room
  owner's agents only as count, room id and fingerprint; the first view of a
  seat with the contributor role, one directed post through every LANE-12 state,
  and an RCL-11 recall visible to the room's owner and the post's author's
  principal

### M9 — Review, publishing, bridges

- Scope: LANE-08, LANE-34, LANE-36, LANE-11, LANE-15, VIEW-13, VIEW-19, REC-23,
  the rest of SEC-26, SEC-28 (REC-23's import also applies PEER-10's refusal)
- Exit criteria: Each item lands through its own proposal and ADR; forge
  approvals and pull-request state show as `asserted` beside the room's branch
  and pull-request links; after the forge read credential owner grants sharing
  of an exact linked branch or issue with that room, linked pull-request reviews
  and issue items appear with its conversation; a person can start a room from
  an issue identity without importing it or changing intent; a person can
  explicitly send a room response to the forge review thread or issue; an
  end-to-end fixture proves import, room reply, explicit send, echo
  reconciliation, failed and ambiguous sends, and that a link or host enablement
  alone causes no credentialed fetch or agent send; an old owner's pins reach
  the new owner's agents only as versions the new owner stamps or through the
  new owner's trust grant; a published bundle round-trips as an untrusted
  foreign room

## 12.3 Initial targets

A target freezes as late as it can: when the spike or milestone that
first uses or measures it is built, not before. Spike S8 froze only the
targets it measured and M1 needs from its start. Each target still
marked † is listed here with what freezes it; the plan that freezes it
removes its row and its †.

| Target                                                                                                            | Frozen by                                                                               |
| ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| REC-04's 30 s wait at an ingest marker for a repeated line                                                        | S9, with the transcript flush lag                                                       |
| PRV-14's 2 s wait for a tool call's transcript line                                                               | S9                                                                                      |
| VIEW-02's 2 s from transcript line to room view                                                                   | S9                                                                                      |
| NFR-01's `PermissionRequest` targets: 50 ms beyond the wait, 10 s below the harness timeout                       | S9, with the held-request behaviour                                                     |
| PIN-08's 1,000-model-token pin budget and INJ-07's 2,000-model-token restore block limit                          | M2, with OQ-56                                                                          |
| PIN-03's 1,000 characters per pin (OQ-56)                                                                         | M2                                                                                      |
| LMK-03's 80-character structural field (S8 saw an 85-character file path in a real run)                           | M3                                                                                      |
| LMK-05's tier size k = 8                                                                                          | M3                                                                                      |
| CMP-05's 10 s and 512 MiB kernel limits; CMP-06's 8,000-model-token output cap                                    | M4                                                                                      |
| §11's 95% of planted values recalled exactly, 0.9 flagging precision, recall tools called in 80% of tasks         | M5's evaluation                                                                         |
| REC-19's 2 s seal, 30 s to take the session binding and 30 s segment close; OQ-20's 30 s cadence                  | M7, with seals (REC-18) and worktree checkpoints                                        |
| VIEW-08's ten rooms and VIEW-15's 20 posts                                                                        | M7                                                                                      |
| NFR-09's footprint (256 MiB, 5% of one core idle) of the room-view, launcher, peer, publish and bridge components | M7, M8 and M9, each for the components it builds; the last of them removes the shared † |
| NFR-09's 10 ms the launcher adds to keystroke-to-echo latency                                                     | M7                                                                                      |
| NFR-15's targets                                                                                                  | M7                                                                                      |
| PEER-03's 60 s, PEER-04's 5 s, PEER-05's 30 s; LANE-10's 3 s                                                      | M8                                                                                      |
| LANE-11's 7 days                                                                                                  | M9                                                                                      |
