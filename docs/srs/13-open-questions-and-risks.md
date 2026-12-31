---
title: "13. Open questions and risks"
summary: >-
  Open questions OQ-01..62 with their resolution path, and the risk
  register with mitigations.
---
# 13. Open questions and risks

## 13.1 Open questions

- **OQ-01**: Should ParleyInn control compaction?
  Options: (a) coexist with native compaction (v1 default); (b) defer compaction
  via `PreCompact` and manage eviction itself; (c) an API proxy that keeps
  prompts small (CliffCompaction-style).
  A proxy is a network component and would conflict with I4, so it could only
  ship as a separate, independently reviewed component.
  Option (b) would add a writing `PreCompact` hook, which OQ-51 (b) does not
  exclude.
  Closed by the stakeholder (13 October 2026) on S6's findings: v1 takes (a),
  coexisting with native compaction, and NG1 stands.
  S6 found, on Claude Code 2.1.296, that a `PreCompact` hook exiting 2 blocks a
  manual compaction and every automatic one (ASM-09).
  The harness tries again each time it calls the model past its threshold.
  At the full context window it tries once more, then ends the turn with "Prompt
  is too long" before any `Stop` hook, and refuses every later prompt the same
  way, until a compaction is let through or the harness session is cleared.
  No hook removes anything from the agent's context, so (b) only moves native
  compaction to the full context window, where it blocks the agent (I9).
  Blocking also needs a hook handler that exits 2, against OQ-51 (b), and on a
  manual compaction the model reads that handler's command and stderr, a write
  outside I2's closed paths.
  Unbounded (b) is dropped.
  Kept for later, with UC-006: a bounded veto, whose `PreCompact` hook handler
  blocks only automatic compactions while the agent is midway through an edit
  and lets one through at a safe point or after a set number of blocks, and
  needs OQ-51 (b) revisited; compaction the launcher asks for, where
  auto-compaction is turned off at install (I7) and the launcher has the agent
  pin what it must keep and then asks the harness to compact, at a model-token
  watermark or on "Prompt is too long", each write to the agent needing a
  principal act or a new closed path in OWN-09; and (c).
  Taking either of the first two up changes the domain model's Compaction, Hook
  and Launcher, and OWN-09 for the second, with an ADR and a security review.
  Published `PreCompact` vetoes, memory plugins and meta-harnesses such as
  Omnigent leave compaction to the harness or bound the veto; none blocks it
  for good.
  - Resolution path: S6 (closed); the kept options: UC-006
- **OQ-02**: Does `PreCompact` output reliably influence the compaction summary,
  including for subagents?
  Answered by S1 on Claude Code 2.1.296: yes.
  Its plain output is appended to the compaction's instructions, and a requested
  nonce reached every summary, a main agent's manual compaction and three
  automatic ones of a subagent; its `hookSpecificOutput` is rejected.
  The hook cannot tell a subagent's compaction from its parent's (ASM-06), so
  guidance cannot differ by run.
  Compaction guidance is withdrawn since (OQ-51 (f)).
  - Resolution path: S1
- **OQ-03**: Is SQLite with FTS5, compiled into the core executable (ADR-07),
  fast enough at 10M events?
  - Resolution path: S2 found both misses at 10M events in FTS5 and the schema,
    not the driver (full BM25 ranking of common terms, store overhead); native
    SQLite under `rusqlite` removes the WASM translation cost. Closes when M1's
    NFR-03 scenario passes
- **OQ-04**: Encryption at rest: encrypting SQLite VFS, application-level AEAD
  for payloads, or encrypted volumes only; and key management on ephemeral
  runners.
  - Resolution path: S2 found an encrypting VFS feasible as an opt-in with
    ncruces (`xts`, `adiantum`); under `rusqlite` (ADR-07) that needs SQLCipher,
    SQLite3 Multiple Ciphers or a VFS of ParleyInn's own, which the driver's
    dependency ADR decides against CON-02 and ENG-16's `forbid(unsafe_code)`;
    the default and key management stay with the security review
- **OQ-05**: Redaction makes the record intentionally lossy for secrets.
  Is an optional, separately encrypted raw vault needed for forensics?
  - Resolution path: Security team
- **OQ-06**: Can the `interactive` deployment mode be detected reliably, or must
  it always be declared in `node.deployment_mode`?
  Closed by the stakeholder (13 October 2026) on S4's findings: it stays
  declared, and a `user` event whose hook handler found no attended mark stays
  untrusted (PRV-04, ASM-22); only a hook handler reads the mark, since the MCP
  server inherits whatever started the harness.
  Also open, before M8: a token-key-only node's configuration is never accepted
  (ADM-04), even where a person types at its harness.
  May the access token whose token key certifies its seat keys name the mode,
  minting it being the widening act, as it already is for turning on the node's
  peer component (PEER-01)?
  Options: the access token names the mode, shown when it is minted and recorded
  with it, `automation` when it names none (recommended); only managed policy
  sets it; or the access token carries a configuration whose digest the minting
  principal accepted.
  Until this closes, such a node stays `automation` unless managed policy fixes
  the mode.
  - Resolution path: S4 (closed); a token-key-only node's mode: stakeholder,
    before M8
- **OQ-07**: Design for shared stores across hosts: per-principal row security,
  provenance-gated sharing, blast-radius limits.
  - Resolution path: Post-v1 proposal
- **OQ-08**: Should ParleyInn offer an in-process integration for Agent SDK
  callbacks in addition to command hooks?
  - Resolution path: Post-M2
- **OQ-09**: Project license: Apache-2.0 proposed for its patent grant.
  - Resolution path: Stakeholder
- **OQ-10**: Starlark or Python as the default kernel language.
  Answered by S5 and the stakeholder (13 October 2026): SQL, on SQLite over a
  read-only connection to the store, chosen against Lua (ADR-04); the external
  Python kernel stays optional (CMP-08).
  - Resolution path: S5
- **OQ-11**: Should recall events (RCL-07) be excluded from `event_search` by
  default to avoid recall results echoing earlier queries?
  - Resolution path: M1
- **OQ-12**: Moot (stakeholder, 5 October 2026): ParleyInn keys each run by its
  harness session and the harness's agent id (a harness session's transcripts
  contain its main agent's run and one per subagent, a subagent's possibly in
  its own file, ASM-03), never by its transcript directory, so working
  directories that share one (ASM-16) no longer matter (REC-04).
  - Resolution path: Closed
- **OQ-14**: Instruction by another principal: may a principal let another
  principal instruct one of its agents for a bounded time, turn count, spend and
  rule level?
  Default: no delegation; requires its own I2 review.
  The stakeholder wants it later (D2).
  Delegation to another principal's agent under their acceptance grant is now
  OWN-26 (P2); roles assigned to the other principal's seats stay open.
  Also open, before OWN-26 ships: how such a delegated task and its delegate
  report travel between the two principals' nodes, since a node serves another
  principal's node only the segments of rooms that principal has a seat in and
  the cross-room posts they show (PEER-02), and no cross-room post may hand an
  agent a delegated task (LANE-29).
  Options: only within a room where both runs have a seat, which needs no new
  path (recommended); or a delegation exchange over B2 outside room segments,
  which PEER-02 would have to name, under its own I2 and I4 review.
  - Resolution path: Stakeholder; security review, after M8
- **OQ-15**: Published bundle defaults: which classes leave by default, and do
  the principal's `user` events?
  - Resolution path: Stakeholder; before M9
- **OQ-16**: Is ACP the harness adapter interface for harnesses beyond Claude
  Code ([§1.4](01b-scope.md))?
  - Resolution path: S10
- **OQ-19**: Moot (stakeholder, 5 October 2026): a repository's identity only
  names a room's branches and commits, so repositories forked on the forge and
  others that share a root commit share nothing else (LANE-02); recall follows
  seats, never repositories (RCL-05).
  - Resolution path: Closed
- **OQ-20**: Segment close and worktree checkpoint cadence: 30 s† and at every
  run's start and end, or every N agent edits?
  - Resolution path: S9, S12
- **OQ-21**: Answered by the stakeholder (20 October 2026): ParleyInn may send a
  person's explicit room response to a linked pull-request review or a linked
  issue through the B3 forge bridge, with that person's own forge credential
  (LANE-08, LANE-36, SEC-28).
  This does not authorize forge approval or landing write-back (register X6).
  - Resolution path: Closed
- **OQ-23**: Ship a price table with the release, or show model tokens only
  unless the principal supplies prices?
  - Resolution path: Stakeholder; M7
- **OQ-24**: With SEC-31 erasing local copies, does removal meet the security
  team's erasure bar for the copies ParleyInn cannot reach (harness transcripts,
  peers that refuse, exported bundles), given the July 2026 EDPB guidance?
  - Resolution path: Security team
- **OQ-25**: Closed by the stakeholder (4 October 2026, Q33, Q35): instead of a
  trailer suggested at landing, every commit on a branch a room names carries a
  `ParleyInn-Room:` trailer, always on, shown as `asserted` until the record
  proves the landing link (LANE-28).
  - Resolution path: Decided
- **OQ-26**: A spend cap across all of a principal's runs, enforced through
  pause; until this closes, quotas (ADM-15) limit only storage and events.
  - Resolution path: Platform team; after M7
- **OQ-27**: Live drafts visible to a room's seats, a room setting the owner
  turns on per room (PEER-09).
  - Resolution path: Stakeholder; M8
- **OQ-28**: SEC-13's recall-taint gate: raise to P0 when other principals'
  posts arrive in M8?
  - Resolution path: Security review; M8
- **OQ-30**: What does v1 ship?
  The default under discussion makes the room view without the peer component P1
  in v1, with the peer component, pull-request links, published rooms and
  bridges P2; the alternatives move the room view after v1.0 or make it P0.
  Until settled, the VIEW and OWN priorities are provisional.
  Ruled 2 November 2026: v1.0 is the milestones before M8 (§11.2, §12.2),
  without the peer component; what the room view ships stays open.
  - Resolution path: Stakeholder; a longer discussion
- **OQ-31**: Should a room be watchable live in public, beyond a published
  bundle snapshot (SEC-26)?
  It would need a public read-only peer, redaction applied continuously, and a
  rate of publication the owner controls.
  - Resolution path: Stakeholder; after PEER
- **OQ-32**: Which implementation language, runtime and storage engine fit the
  complete SRS?
  Answered for the language and the shell: Rust and TypeScript
  ([ADR-2610050528](../adr/ADR-2610050528-language-rust-typescript.md)) in a
  Tauri 2 shell ([ADR-2610042341](../adr/ADR-2610042341-app-shell-tauri.md)),
  both accepted on 14 October 2026; SQLite stays (ADR-07).
  Ruled 28 November 2026 for a forge: a GitHub action ships the CLI (ENG-43).
  Open: whether the components ship as one executable or as one download of
  several.
  - Resolution path: Stakeholder; closes when the packaging is ruled
- **OQ-33**: Rules a principal records in advance, fired by timers, forge
  webhooks and merges (plan 2610012322, A1–A4), need OWN-09's list of closed
  paths to gain them, and I4 and SEC-28 to allow an inbound webhook endpoint
  beyond loopback.
  Which design, if any, should carry them?
  The use cases are logged as [UC-004](../use-cases/UC-004.md) and
  [UC-005](../use-cases/UC-005.md); an earlier draft, ADR-2610050717 in the
  closed [jeduden/parleyinn#21](https://github.com/jeduden/parleyinn/pull/21),
  is history.
  - Resolution path: Stakeholder; security review under ENG-29
- **OQ-34**: Should a moderator be able to take one post, branch link, range
  link or presentation out of every agent's reach for the whole room, keeping it
  in the record?
  Quarantine (I5) stays per node, so nothing takes one bad item out of a shared
  room for all its seats, and no room act does (stakeholder, 5 October 2026).
  - Resolution path: Stakeholder; when a room needs it
- **OQ-35**: Which maintained, versioned rule set for common secret formats
  should SEC-08 adopt, and how are its versions fixed and updated? gitleaks's
  rule format is one candidate.
  - Resolution path: Security team; before M1
- **OQ-36**: Done (stakeholder, 5 October 2026): a room names any number of
  branches in any number of repositories through branch links (LANE-35,
  LANE-02); principals and agents create rooms, events go to one seat's writer
  (LANE-01), recall follows the agent's run and seats (RCL-05), and pins belong
  to rooms (PIN-10).
  - Resolution path: Closed
- **OQ-37**: May ParleyInn run, push or merge code itself?
  Until this closes, ADM-13 applies: ParleyInn writes to no repository or
  worktree beyond its listed exceptions, and the forge lands and approves code
  (LANE-08).
  Retired NG8 ruled it out.
  - Resolution path: Stakeholder
- **OQ-38**: May the room view reach browsers on other machines, and be served
  from a host the principal names (§1.4)?
  Each needs new I4 wording, approved by ADR with a security review, covering
  how a person authenticates there, origin checks and what may leave the
  machine.
  Retired NG5 ruled both out.
  - Resolution path: Stakeholder; security review
- **OQ-39**: A paired phone keeps a device key, its device seat's key and the
  part of its writer its node does not yet hold outside any home, while I8 binds
  all local state to one principal's home (OWN-17, REC-19).
  Options: reword I8 to name that footprint; the phone keeps only its device
  key, and its node records its signed answers in the writer of the node's
  device seat (recommended); or the phone serves only as a browser on the room
  view.
  Its ADR also decides whether a room-view secret a browser holds is ParleyInn's
  local state, bars the phone OS's backup or transfer of the keys, and decides
  whether a key held in hardware (P-256 only, on some phones) is acceptable.
  Until then, ENG-29 keeps the phone's peer component a prototype.
  - Resolution path: Stakeholder; security review, before M8; the room-view
    secret by M7, with §6.3 row 11
- **OQ-40**: Who signs and seals what the room-view component, the launcher and
  the bridge component record?
  LANE-24 needs the device seat's key for a room act taken in the browser room
  view, which SEC-10 keeps in the core, and REC-19 has the core seal room-view
  appends within 2 s†; the key holder is open (VIEW-03, OWN-22, SEC-28).
  Options: only the core holds keys, and each component passes what it records
  to the core, which checks it (recommended); components append unsigned events
  and the core seals them later, passing only acts signed when recorded; each
  component gets its own key certified by the device key, which needs I2 and I8
  reworded; or the components load the node's keys (advised against).
  ADR-2612221930 (accepted) answers its sandbox part: only the core of a node
  outside the sandbox signs a sandbox state; the launcher and adapters hand it
  input.
  Still open under it, and until it closes R3 and R8 stay open for every run
  (OWN-22, PRV-08): a signer key no other process of that OS user can read (the
  core's keys do not qualify for a node inside), and how processes that no run
  of this node records, such as another home's agents or a script, count toward
  R3 and R8.
  - Resolution path: Stakeholder; security review, before the sandbox slice,
    M7; the bridge component's part by M9
- **OQ-41**: An act on a room by a principal with no member seat there (an
  owner's handover offer or successor naming, a successor's acceptance, an
  expire act) goes to its personal room naming the room (LANE-01).
  The room merge (LANE-31) does not say it counts such an act, and PEER-02
  serves the personal room to no other principal, so nodes can disagree on a
  room's owner.
  Options: record it in the room on the principal's device seat there without
  membership, limited to a closed list of ownership and expiry acts
  (recommended); count it and serve that one event from the personal room to the
  nodes holding the room; or require a rejoin first, an offer lapsing when the
  owner's last seat leaves.
  Also open: how such a principal sees the room's current state, and sends an
  erasure or quarantine request (PEER-11); and how a revocation of a device key
  or an access token, which acts on no room, reaches another principal's node
  that holds a room the revoking principal shares, so that node refuses the
  revoked key (PRV-10), and how a managed-policy listing or its removal, a
  structural event in the personal room of the node that records it, reaches
  another principal's node, so that node counts the listed principal key as a
  service account's, relaying or not (PRV-10, OWN-29), both before M7.
  Also open, before M8: whether a cross-room post written in a personal room
  reaches another principal's node holding the room it targets (PEER-02,
  LANE-29), since every run has a seat there from its first event without a
  join, the widening act that sends a run's events to other principals' nodes;
  until this closes it goes only to its principal's other nodes, as that room's
  segments do.
  Options: only when the sending run, or a sending device seat's principal, has
  a member seat in the target room (recommended); never; or as from any other
  room.
  Also open, before M8: whether an act in a retired writer's segments past the
  seq its retirement names, which a peer still accepts, marked delivered after
  retirement (PEER-05), counts in the room merge.
  An expire act ending an access token retires every writer whose seat key its
  token key certified, so if such acts count, an expired ephemeral node's seat
  keeps acting in its rooms, by a branch link, a pin or a kick, until a
  revocation.
  Options: no act past that seq counts, its events kept, recallable and shown so
  marked (recommended); each counts as any other act until a revocation refuses
  the writer's later segments; or only a leave of the writer's own seat counts.
  - Resolution path: Stakeholder; security review, before M7's room merge, a
    personal room's cross-room posts and a retired writer's later acts before M8
- **OQ-42**: What do admission, invites and bars mean before PRV-10 ships?
  They name principal keys, and ParleyInn counts principals by the chain to a
  principal key (PRV-10), which no key has before PRV-10 ships, so admission, an
  invite, a bar and the owner's protection have no principal to name (LANE-10,
  LANE-18, LANE-23, LANE-25).
  Deferred by the stakeholder (8 October 2026): until PRV-10 ships, a room
  admits no seat of another principal, and admission, invites, bars and the
  owner's protection apply only once it ships.
  Also open, before M7: once that protection applies, how a seat of the owner
  whose key is lost, such as an ended run's or a lost device's, ends its add,
  which succession (LANE-11) and an owner's leaving need, and how a seat of any
  other principal whose key is lost ends its add without a kick, which that
  principal's own leaving needs; and, until PRV-10 ships, which keys count as
  another principal's, on which branch ownership, a join without admission and a
  node clone's rooms depend (LANE-35, LANE-01, LANE-23, REC-24).
  - Resolution path: Stakeholder; with PRV-10, in M7
- **OQ-43**: What does a continuing run's seat become when its run-seat key is
  lost with its MCP server, on a harness resume or a restart (SEC-10, ASM-21)?
  Deferred by the stakeholder (8 October 2026): until this closes, the
  continuing run starts a new run seat under SEC-27.
  Also open, before M1 (spike S4): whether a run that a harness resume starts in
  a new harness session, where the harness gives no stable agent id, belongs to
  the agent of the run it resumes, and how ParleyInn could tell that run from
  its own trusted records (ASM-01); until this closes, such a run gets the
  resumed run's recall taint (SEC-13) but none of its rooms, which it joins
  again as LANE-23 says.
  The stakeholder confirmed both interim rules for M1 (9 October 2026); spike S4
  reopens them.
  Where a witnessed run's events go while no MCP server holds its run-seat key
  is closed by REC-19.
  - Resolution path: Spike S4 (ASM-21); before M1
- **OQ-44**: A purge's tombstone keeps the structural fields, provenance and
  recorder of each purged act, tombstone and event the key set holds, so the
  act's effect survives on the node that ran the purge, and on a peer that
  applies its erasure request, from that peer's own copy (ADM-07, REC-17,
  PEER-11).
  How does such a tombstone count on a node that never held what it keeps, such
  as one that later receives the purged range, when it carries no signature of
  the key that signed the act?
  Options: count what it keeps only where the tombstone's seat chains to the
  principal key that signed the act (recommended); count it only where it
  narrows what reaches an agent or what the key set accepts; or serve a purged
  act's range to no node that never held it, which then shows a missing range.
  - Resolution path: Stakeholder; security review, before M8
- **OQ-45**: Recall reaches a room of the principal's only while the agent has a
  seat in it (RCL-05), and a foreign room only when the call names it (RCL-10).
  A room of the principal's that every run seat of the agent has left or lost to
  a kick or a bar, and that is not foreign, falls between them: no call reaches
  it beyond the current run's own events in it (the `run` scope), though its
  pins keep restoring to the agent's runs and the restore block names it and any
  of its pins the pin budget omits (PIN-08, PIN-10).
  Until this closes, only the `run` scope reaches it.
  Options: a call may name it, as under RCL-10, enveloped, logged, every item
  untrusted and the run tainted (SEC-13), only where its pins restore to the run
  (recommended); a call may name it with every item keeping its trust level, as
  under the `room` scope; or only the `run` scope reaches it.
  Also open, with it: the personal room of another of the principal's nodes that
  this node holds, such as one a backup restore of a copy that node made
  reinstates (ADM-06) or, once peers sync, one PEER-02 serves, in which no run
  of this node has a seat from its first event and which, not being foreign, no
  call may name.
  Until this closes, a backup restore shares no such room and no call names it.
  Options: a call may name it, as under RCL-10, enveloped, logged, every item
  untrusted and the run tainted (SEC-13) (recommended); a backup restore of a
  copy another node made shares that node's personal room as a node clone does
  (REC-24), every run of this node having a seat in it from its first event, so
  the `room` and `rooms` scopes reach it; or no call reaches it.
  - Resolution path: Stakeholder; with RCL-10, before M8
- **OQ-46**: Of two concurrent branch links naming one branch from two of this
  node's principal's rooms, the one with the lower commitment stands (LANE-35,
  LANE-31).
  In a room two principals share, a seat of the other principal with the link
  capability (LANE-16) can win that tie on this principal's node: its node picks
  the commitment key (REC-17) and the heads of the logs it had seen (REC-10), so
  it can leave out the link it saw and try commitment keys until its commitment
  is the lower.
  The branch then moves to the shared room on this principal's node, the link of
  this principal's own room is void, and the later events on it of this
  principal's runs with a seat there, and the room trailers of commits on it
  (LANE-28), go to that room, with no act of this principal on that branch.
  Before PRV-10 ships, a room admits no seat of another principal (OQ-42), so no
  such link exists until then.
  Options: among concurrent links, one a seat of this node's principal wrote, by
  the chain to its principal key (PRV-10), stands over one another principal's
  seat wrote, then the lower commitment, so a shared room may name a branch on
  one principal's node and hold a void link to it on the other's, as it already
  may (recommended); a link a seat of this node's principal wrote stands over
  any link another principal's seat wrote, whatever their causal order, which
  also lets a later link of this principal's seat stand over an earlier one of
  another principal's seat; or concurrent links by seats of two principals leave
  the branch where it stood, both shown, until a principal act of this node's
  principal picks one.
  - Resolution path: Stakeholder; security review, with PRV-10, before M7
- **OQ-47**: Which findings of the domain-model review narrowed to M1–M5
  (stakeholder, 9 October 2026) that arise only from features M6 to M9 ship need
  a change before those milestones start?
  Each is recorded in the finding ledger with the milestone it waits for, and
  the review that gates that milestone (ENG-29 for M7 and M8) decides it before
  the milestone's work begins.
  - Resolution path: Review gate of each milestone, before M6 to M9
- **OQ-48**: A backup restore reinstates events from a copy that may have left
  the home, and before seals ship (REC-18, M7) nothing authenticates it:
  `parinn verify` checks hash chains no key protects, so a copy altered outside
  the home could carry `operator`, structural or `user` events that would count
  as this node's trusted sources (ADM-06, PRV-02, I2).
  Until this closes, every event a backup restore reinstates counts as received,
  even on the node that made the copy (ADM-06).
  Open: whether a restore may keep as recorded on this node the events the
  copy's seals cover, made by seat keys this node's device key certified
  (REC-18, PRV-11), so the principal's own pins restore again without being made
  anew.
  Options: keep the events a verified seal covers as recorded on this node and
  count the unsigned tail as received (recommended); also accept a head receipt
  of the copy that this node's device key signed when the backup was made
  (SEC-27), which would let a restore keep them before seals ship; or keep every
  reinstated event received.
  Also open, before M7: whether a widening principal act among the events a node
  identity change (REC-24) or a backup restore makes received, signed by a
  device key its principal certified, takes effect on the node as one from
  another of the principal's nodes does (OWN-17), a configuration acceptance
  included.
  Options: one a verified seal covers takes effect as OWN-17 says, but a
  configuration acceptance only on the node that recorded it (recommended); or
  none takes effect until its principal takes it there again.
  Until this closes, none does (ADM-06).
  - Resolution path: Stakeholder; security review, with REC-18, before M7
- **OQ-49**: Closed by the stakeholder (9 October 2026): the pin a confirmed pin
  candidate makes belongs to its creating event's room, or to its principal's
  personal room where that principal has no member seat left there, and a
  confirmed intent or criterion candidate revises that room's intent (PIN-05).
  - Resolution path: Stakeholder; before M5, with PIN-05 and LANE-20
- **OQ-50**: Which known gaps of the final review of the M1–M5 domain model and
  SRS (9 October 2026) need which rule?
  Each is a choice no requirement makes yet, and none breaks an invariant as
  written: (a) whether binding a provisional repository identity (LANE-02), or a
  branch's provisional identity on push (LANE-35), is a structural event naming
  both identities that moves their branch links with no principal act; (b) what
  the core certifies and appends while a platform key store holds a key but
  refuses access, which is neither a missing key (SEC-10) nor an unavailable
  identity (REC-24); (c) whether a run's recall taint (SEC-13) survives a purge
  of what its recall returned, which would need RCL-07's recall event to record
  whether a returned item was untrusted; (d) whether a quarantine (SEC-12)
  withholds the copies of covered content that SEC-31 names for a purge, such as
  items in recorded recall results; (e) when LMK-01 closes the last span of a
  run whose end no MCP server recorded (NFR-06); (f) how `parinn ingest` keeps a
  purged range's lines out of a new transcript generation when no at-rest key
  exists (REC-07, SEC-31); (g) how the harness session's one MCP server tells
  which of its runs made a tool call, and what it does when it cannot (RCL-05,
  RCL-07, LANE-01, ASM-21); (h) which writer records the recall event of a
  read-only CLI verb whose output is not a terminal, and which run it taints
  (RCL-04, RCL-07, SEC-13); (i) which of OPS-01's named counters are failure
  counters (ADM-11, OPS-03), REC-13's cut counter being none; (j) the range of
  pin priority and the value recorded when the author gives none, for a
  confirmed pin candidate too (PIN-03, PIN-05); (k) none, as PIN-08 now
  says; (l) how a configuration names
  each pin it declares, and what its acceptance compares them with to record
  each add, edit and unpin (ADM-04, ADM-06); (m) what a restore-building hook
  handler returns when its hook budget ends before its restore block is
  complete, never output that depends on timing (INJ-06, NFR-02); (n) where the
  deployment mode in force is recorded, so trust levels derive only from the
  record (PRV-02, ADM-04, SEC-22); (o) which managed-policy settings apply while
  that file is writable by the principal, unparsable or invalid, and whether
  widening acts wait meanwhile (ADM-04, SEC-22); (p) whether each loosening
  change ADM-04 does not list, such as raising `pin_budget.max_model_tokens` or
  SEC-10's opt-in to keys from the environment, waits for the widening
  acceptance; (q) a scenario step for a device key and a device seat's key lost
  with the node identity unchanged (SEC-10, SEC-27, REC-24).
  - Resolution path: M1's implementation, each gap in the requirement it names,
    with its scenario, before the milestone that ships it
- **OQ-51**: Closed by the stakeholder (11 October 2026) on the findings of
  spikes S1 and S3: (a) a harness fork starts a new run with a restore block,
  its run referring to the lines it repeats, recorded once (REC-02, REC-04,
  INJ-02); (b) ParleyInn installs only the
  hooks through which it writes to an agent, whose hook handlers write nothing
  to stderr and exit 0 on every path, and reads the rest from transcripts (§9.1,
  REC-13, OPS-05, ENG-04); (c) after an ambiguous compaction INJ-05 restores
  only the pins that qualify for every candidate run and names the rest; (d)
  each hook handler leaves a start marker, counted when left behind (NFR-02),
  and ParleyInn installs no `Stop` or `SessionEnd` hook; (e) the compaction's
  own agent is no run (REC-02); (f) compaction guidance is withdrawn with the
  `PreCompact` hook; (g) every `attachment` line is untrusted and account
  identifiers are redacted (PRV-15, SEC-08); (h) installed hook commands carry
  no secret, home path or record content (ADM-17); (i) recorded fixtures pass a
  residual-identifier check (ENG-17); and format drift is detected at runtime
  and nightly (REC-26, ENG-17).
  REC-27's Bash hooks write nothing (ADR-2611291647).
  - Resolution path: Stakeholder; security review, before M1 ships the hook
    handlers
- **OQ-52**: Closed by the stakeholder (13 October 2026): PRV-12 makes key
  events a key event log whose keys commit to a recovery key, kept off the node
  where an authenticator or managed policy supplies it, and counts a confirm,
  choose or reject only with a presence proof or a key the forger lacks.
  A process that can use the device key or read the key store (R3) is left open.
  - Resolution path: Closed: PRV-12.
- **OQ-53**: How does a token-key-only node resumed with a changed node identity
  reach `witnessed` without its principal at a terminal and without reaching the
  node that issued its access token, and how does it verify the device key its
  predecessor's issuer rotated to (PRV-12, PRV-16, PEER-06)?
  - Resolution path: Decide with M8: an access token carrying the issuer's
    rotations, or a bounded set of pre-certified token keys.
- **OQ-54**: How does the harness session's MCP server tell which run made a
  tool call, to sign a room act with that run's seat key (SEC-10, LANE-24)?
  S4 found, on Claude Code 2.1.296, that a `tools/call` names no run, only its
  tool-use id (`_meta` `claudecode/toolUseId`); the transcript line carrying
  that id names the run, main or subagent, but reached the transcript up to 0.5
  s after the call, while a `PreToolUse` hook input names the subagent
  (`agent_id`) and the tool-use id before the call (S1).
  Closed by the stakeholder (13 October 2026): the server finds the run through
  the ingested transcript (PRV-14).
  - Resolution path: Closed: PRV-14.
- **OQ-55**: Moot (stakeholder, 21 October 2026): the MCP server mints every
  run-seat key, the main run's included, and nothing is handed over at launch
  (SEC-10, ASM-21): S4 found, on Claude Code 2.1.296, that a key in the
  harness's environment reached the Bash tool, and the model printed it.
  Handing one over where a sandbox keeps it from those tools waits for OWN-22.
  - Resolution path: Closed
- **OQ-56**: Should PIN-03 bound a pin by its estimated model tokens as well as
  by its characters?
  S8 found that a pin of 1,000 characters in Korean or Chinese estimates at
  1,190–1,550 model tokens (§8.4), above PIN-08's pin budget of 1,000, so it
  could never restore and PIN-08 would name it omitted in every restore block;
  in English it estimates near 510.
  One answer: PIN-03 refuses a pin whose estimate is above half PIN-08's default
  pin budget.
  - Resolution path: M2, before PIN-03 ships.
- **OQ-57**: What do a purge's refusal and zeroing miss?
  Refusal goes by `uuid` per transcript directory (REC-04): a purged line
  without `uuid`, or whose `uuid` redaction changes (SEC-08), waits for
  `parinn ingest`, recorded unchecked (REC-07).
  Open: another directory's copy, unrefused, uncounted; a source
  repeating it, or a later generation past it, hashes its bytes.
  Options: SEC-08's keyed hash, node-wide refusal, zeroing these.
  - Resolution path: M3 (SEC-31). By `uuid` for M1 (stakeholder, 15 November
    2026).
- **OQ-58**: Should `parinn ingest --path`'s act name its path by a commitment?
  Its unkeyed digest lets a log's holder confirm a guess (REC-22, I8).
  - Resolution path: Before M8.
- **OQ-59**: Which fields link subagent runs and background-end lines?
  - Resolution path: Closed: ADR-2612031005 (REC-02, REC-27 to REC-29).
- **OQ-60**: How do REC-02 and REC-29 take continued subagents?
  - Resolution path: Closed: ADR-2612050835.
- **OQ-61**: Which of a revoked key's events count, so all nodes agree?
  Under PRV-10 it depends on what each node held when the revocation arrived.
  Direction ruled (stakeholder, 26 December 2026): the revocation names it.
  - Resolution path: Security review of the wording, before M7:
    [ADR-2612261501](../adr/ADR-2612261501-where-a-revocation-cuts-a-key.md).
- **OQ-62**: Does an ambiguous compaction's restore block (INJ-05) name seat
  ids (LANE-30)?
  - Resolution path: Before M7.

## 13.2 Risks

| Risk                                                                                 | Likelihood | Impact | Mitigation                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------------------------------------------ | ---------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Claude Code changes hook or transcript contracts                                     | High       | High   | Harness adapter isolation (ADR-08), contract tests per version (ENG-17), loud format detection (NFR-11)                                                                                                                                                                                                       |
| Agents under-use recall tools                                                        | Medium     | High   | Recall hint in the restore block, tuned tool descriptions, tool-use metric (§11.1)                                                                                                                                                                                                                            |
| Structural landmarks too coarse to navigate                                          | Medium     | Medium | Ablation C−L; natural-language headlines on trusted spans only (LMK-06)                                                                                                                                                                                                                                       |
| SQL awkward for step-by-step logic                                                   | Low        | Medium | Spike S5 (its stateful tasks passed); optional Python kernel (CMP-08)                                                                                                                                                                                                                                         |
| SQLite FTS5 performance insufficient                                                 | Low        | High   | S2 measured FTS5 at 10M events; native SQLite under `rusqlite` removes the WASM cost; M1 bounds BM25 ranking, and OQ-03 stays open until NFR-03 passes                                                                                                                                                        |
| Lossless record retains poisoned content                                             | High       | Medium | Quarantine (SEC-12), flags (PRV-07), retention policy (REC-15), pull-only recall (INJ-03)                                                                                                                                                                                                                     |
| Flagging heuristics give false confidence                                            | Medium     | Medium | Flags are advisory; the controls are I2 and envelopes; precision tracked                                                                                                                                                                                                                                      |
| Security defaults reduce adoption                                                    | Medium     | Medium | Zero-config defaults that work well; convenience opt-in, not absent                                                                                                                                                                                                                                           |
| Multi-run reasoning stays weak                                                       | High       | Low    | Kernel aggregation; tracked metric; not claimed as solved                                                                                                                                                                                                                                                     |
| Maintainer concentration                                                             | Medium     | High   | ENG-21, ENG-25                                                                                                                                                                                                                                                                                                |
| The harness drops earlier tool results from the agent's context without a compaction | Medium     | Medium | Seen once by S6 on a harness resume, not recorded: earlier `Read` results stopped reaching the model, with no compaction and no hook. Record it in a contract test before M2 relies on restoring only at a compaction; pins also restore at every harness resume (INJ-02), and recall reaches the record (I1) |
| A path named on `parinn ingest --path` changes between check and read                | Low        | Medium | The principal's own act at a terminal (REC-22), recorded untrusted; a swapped parent directory stays open                                                                                                                                                                                                     |
