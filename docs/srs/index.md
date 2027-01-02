---
summary: >-
  The ParleyInn Software Requirements Specification — the normative
  source for every requirement id a feature scenario is tagged with.
---
# ParleyInn — Software Requirements Specification

|                             |                                                                                                                                                                                                                                                                                                                                                           |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Product**                 | ParleyInn — lossless, security-first context layer for long-running Claude agents                                                                                                                                                                                                                                                                         |
| **Version**                 | 5.4-draft                                                                                                                                                                                                                                                                                                                                                 |
| **Status**                  | Draft; §1.3 approved in [ADR-2610112004](../adr/ADR-2610112004-derived-artifacts-by-content.md), [ADR-2612251038](../adr/ADR-2612251038-capture-off-and-counted-audit-entries.md), [ADR-2612251200](../adr/ADR-2612251200-each-invariant-is-a-rule-then-its-lists.md) and [ADR-2612311139](../adr/ADR-2612311139-i2-states-who-has-authority.md) (ENG-29) |
| **Date**                    | 2027-01-02                                                                                                                                                                                                                                                                                                                                                |
| **Implementation language** | Rust; TypeScript for the UI page ([ADR-2610050528](../adr/ADR-2610050528-language-rust-typescript.md))                                                                                                                                                                                                                                                    |
| **Stakeholder**             | @jeduden, also the security reviewer                                                                                                                                                                                                                                                                                                                      |

## Change log

- **0.1**, 2026-09-29: Initial requirements
- **0.2**, 2026-09-29: Intent, invariants, concern traceability
- **1.0-draft**, 2026-09-29: Full rewrite: verifiable requirements, trust model,
  event-sourced design, assumptions register, engineering and verification plan
- **1.1-draft**, 2026-09-29: ENG-21: agents review each other's changes; the
  stakeholder approves requirement and gate changes
- **1.2-draft**, 2026-09-29: ENG-26: design decisions as ADR files; ENG-18
  justifies dependencies through them
- **1.3-draft**, 2026-09-30: ENG-27: injected drift proves every
  record-keeping check in CI
- **1.4-draft**, 2026-09-30: ENG-28: a reviewer app posts agent approvals,
  through a gate the reviewing agent cannot reach
- **1.5-draft**, 2026-10-01: ASM-11..16 and PRV-08 from a review of sottochat's
  transcript parser: harness context in attachments, structure-only provenance,
  missing timestamps, a closed kernel allow-list (CMP-03), OQ-12
- **2.0-draft**, 2026-10-03: The room: one signed log per writer, network
  boundaries B0–B3 (I1, I2, I4, I5, I8 and I10 reworded), the LANE, VIEW, OWN
  and PEER families, personas U1–U9 with Appendix C, the boundary register and
  the room vocabulary, from plan 2610012322's proposal; blind peers another
  entity can host (PEER-12); agent-to-agent delegation (OWN-23 to OWN-26,
  VIEW-20); room visibility and invite links (LANE-17, LANE-18); subagents
  sharing a worktree (LANE-19)
- **2.1-draft**, 2026-10-05: OQ-32 answered for the language and the shell: Rust
  for every process around one core library, TypeScript for the one UI page,
  Tauri 2 as the app shell
  ([ADR-2610050528](../adr/ADR-2610050528-language-rust-typescript.md),
  [ADR-2610042341](../adr/ADR-2610042341-app-shell-tauri.md), both proposed);
  CON-01, CON-02, CON-03, ENG-01 to ENG-05, ENG-07, ENG-09, ENG-11, ENG-13,
  ENG-16, ENG-21, INJ-03, SEC-07, OPS-05, ADM-01, NFR-10, NFR-13, ADR-04,
  ADR-06, ADR-07, S2, S7, OQ-03, OQ-04 and OQ-32 restated for Rust and
  TypeScript; INJ-03 tightened (private fields, no public way to build or change
  a `TrustedText`) and OQ-04 reopened (the encrypting VFS left with ncruces)
- **2.2-draft**, 2026-10-05: The stakeholder's decisions of 5 October 2026:
  LANE-07 retired, its id left unused, since approval belongs to git and the
  forge (LANE-06 loses `contains approved diff` and `landed-not-approved`;
  LANE-08 shows forge approvals and pull-request state as `asserted` and links
  branches to their pull requests; LANE-12, VIEW-19 and OWN-27 follow); PRV-10
  raised to P1 in M7, seats grouped by person (LANE-23); notices need the room
  owner's allowance and the agent's person's opt-in (INJ-10, LANE-25, LANE-30);
  a `pick` room act (LANE-16, LANE-24, LANE-31, VIEW-22); expiry as an `expire`
  act (LANE-11, LANE-25, LANE-31); `room_link` within the agent's own room
  (LANE-21); unstamp a cut; SEC-08 tool-neutral, with OQ-35; rooms spanning
  repositories recorded as OQ-36; the room model: composition, joining, roles,
  moderation, room pins, the outcome window, trust grants, commit trailers, the
  one conflict rule and stamps (LANE-23 to LANE-32, VIEW-22, OWN-29, PEER-13,
  SEC-32); later that day, `expire` as a node-recorded act signed with the
  node's device key (LANE-11, LANE-24, LANE-25, LANE-31); restore-block rooms
  derived from the run's recorded joins, with no harness-supplied ids (PIN-10,
  LANE-01, LANE-23, LANE-30, §9.1, ASM-21); seat keys in the MCP server's memory
  only (SEC-10, T29); re-signing replaced by stamps (PIN-10, LANE-11); `/intent`
  room-wide and widening (LANE-20); room, owner and `expire` acts merged by one
  rule (LANE-31); facilitator summaries (LANE-33, `room_summary`); a `verdict`
  pin type (PIN-06); LANE-27 excepts the pins PIN-10 restores; SEC-08's storage
  key defined
- **2.3-draft**, 2026-10-05: The SRS speaks only in the domain model
  ([domain-model.md](../domain-model/index.md)), from the stakeholder's
  decisions of 5 October 2026: session and project are no ParleyInn concepts; a
  run (one agent run as the harness reports it) holds seats, its personal-room
  seat from its first event and one per room it joined, and carries recall
  taint, sandbox state, seat keys, the kernel namespace and spans; a subagent is
  its own run; a writer is one seat's log, and each event goes to exactly one
  seat's writer (REC-02, REC-04, LANE-01, LANE-23); every person has a personal
  room; people and agents create rooms, never ParleyInn, with no automatic room
  per branch (LANE-01, `room_create`, `parinn room create`); rooms span
  repositories, a repository's identity only links branches and commits
  (LANE-02, `parinn repository`), closing OQ-12, OQ-19 and OQ-36; seat replaces
  participant and player, the participant role becomes contributor, and person
  replaces tenant outside I4 and I8 (`home_id`); every pin belongs to one room,
  a `/pin` to the room the run works in or its personal room (PIN-10, OWN-11,
  OWN-12); recall defaults to the agent's own run, `scope` `run`, `room` or
  `rooms` (RCL-05, §9.2, §9.6); one store per home, partitioned by writer (§4,
  §8); purge, quarantine and retention by room, run, seat or writer, actor,
  range, time and class (ADM-07, SEC-12, SEC-22, REC-15); per-store scale
  (NFR-01, NFR-05); repository configuration (ADM-04, SEC-11); tokens and
  certificates scoped to rooms (PRV-10, PEER-06); `parinn verdict` replaces
  `parinn judge` (OWN-27, LANE-22, VIEW-21, VIEW-22, SEC-32); a login credential
  (SEC-20); I1 and I5 say agent runs and runs; §1 split into one file per part,
  with §1.3 in invariants.md, and the glossary moved into the domain model,
  which the SRS links to; NG5 to NG8 retired: a web service as a target
  interface in four paced stages (§1.4, OQ-38), Claude first (§1.4), room
  summaries in scope (LANE-33), and running, pushing or merging code open as
  OQ-37
- **2.4-draft**, 2026-10-06: Domain model v2 adopted
  ([domain-model.md](../domain-model/index.md)): principal replaces owner,
  operator and tenant (principal act, principal key, principal surface), service
  account replaces bot, moderator replaces the operator role, seat key and seat
  certificate replace writer key and writer certificate, the launcher
  (`parinn launch`) replaces the run component, own check and witness check
  replace own run and witness run, attempts are dropped so a room names branches
  through branch links, room acts, principal acts and expire acts are split by
  signer (LANE-31, OWN-11), and I1, I2, I4, I5, I6 and I8.
  Later that day, the stakeholder's second-round model decisions: a pin that
  restores changes only by a widening principal act of its author's principal,
  every act is classified as a room act or a principal act of one class, a
  member is a seat, a seat has one current seat key and a token key may stand
  between device key and seat key, the room view has seven surfaces,
  appointments and the facilitator are defined, configuration keys, MCP tools
  and CLI commands are renamed to the model (`deployment.mode`,
  `restore_block.*`, `stat_list`, `parinn counter ack`), erasure and purge
  requests are separated, and integrity status and the launcher replace chain
  status and the run component; I1, I2 and I3, adding `harness_meta`,
  interactive `user` turns and the pins a trust grant covers to the trusted
  sources.
  Then the stakeholder's third-round decisions: a room act never changes any
  restore block, so a stamped version keeps restoring until its stamper unstamps
  it; the device seat is the one seat kind for acting without a run, replacing
  the service-account seat; a member is a seat whose add stands; only a bundle
  is imported, a transcript is ingested (origin `ingested`); notifications may
  go through the notification bridge; trust levels are per event for one
  principal's agents; the harness adapter is split between the core and the
  launcher; I2, I3, I4 and I8
- **2.5-draft**, 2026-10-06: The stakeholder's fourth-round model decisions:
  unsigned trusted sources count only on the node that recorded them while what
  the principal signed crosses nodes; the creating seat is a member through its
  create room act and any seat joins; the owner's device seats have every room
  capability; token-key nodes, the facilitator and paired phones each have a
  device seat and a sealing key, and a run's MCP server seals its writer; words
  with two senses are split (Asking, presence proof, access and model tokens,
  backup restore); config keys `node.deployment_mode` and `retention_policy.*`;
  I1, I2, I4, I7 and I8.
  Then the fifth-round decisions: own posts reach agents only by recall or
  endorsement; trust-grant revocation and ending delegation or acceptance grants
  are cut; segments are encrypted to device keys; pick order; room settings are
  room state; a paired phone never joins; principal acts route by the signing
  device's seat; no invariant changes
- **2.6-draft**, 2026-10-06: The stakeholder's sixth-round model decisions: a
  paired phone's personal-room device seat is a member with no add, and a paired
  phone may read and allow or deny held permission requests (PRV-10, OWN-17);
  after a moderator's unpin a device-seat pin keeps restoring to every agent it
  restored to (LANE-26); a device seat's posts are `post`, its pins `operator`;
  the facilitator writes room summaries through its node's CLI,
  `parinn room-summary write`; the unclassified principal acts are classed
  (OWN-11, OWN-12); PRV-10 states who certifies a service account's principal
  key; store, backup, transcript generation, at-rest key and rendering are
  defined (`parinn export --rendering`), and derived artifact replaces
  projection and derived state; `room_join_request`,
  `parinn join-request accept` and `kernel_variable_list`; invisible characters,
  directed posts and the token-key-only node; I2, I4, I8 and I10.
  Then the seventh-round decisions: the harness adapter is no component, split
  between the core and the launcher; a principal act on a room is recorded on
  the signing device's seat there, which joins without admission when its
  principal has a member seat in it, so an owner whose seats have all left acts
  from its personal room; one facilitator per room; the git carrier is enabled
  per remote by the node's principal and per room by the owner; the forensic
  view opens from the Room page's quarantine list; a subagent is a delegate;
  expire acts are `operator`, run-seat pins `assistant` and a retention purge's
  tombstone structural; a token-key-only node's pins restore only once stamped;
  recall extends to the cross-room posts a room shows; requirements say the
  agent where they meant Claude; VIEW-18 drops the sample room; I2 and I4.
  Then the eighth-round decisions: only a pin written from a device seat
  certified through a device key restores unstamped (PIN-10); a principal act on
  a room its principal has no member seat in, or one a paired phone signs, goes
  to the device seat in the personal room, naming the room, which shows it by
  address; pins stay frozen whenever every seat of the owner has left, until a
  handover, a succession or the owner's rejoin (LANE-11); PRV-01 gains
  `structural`, and a room act takes its seat's pin class; a confirmed intent or
  criterion candidate is a new intent version; taint excepts sanitized
  structural fields; landmarks carry no user-turn excerpt (LMK-02); a stage-one
  phone is a principal surface, not a paired phone; `parinn join-request make`,
  `parinn visibility|admission|room-setting set`, and `parinn access-token mint`
  in place of `parinn peer invite`; I5's title.
  Then the ninth-round decisions: terminal takeover is the harness's own
  channel, never a principal act (OWN-02, OWN-19); a post takes `post` and every
  other room act its seat's pin class (PRV-01); only the owner confirms an
  intent or criterion candidate (PIN-05, LANE-20); the owner's device seat may
  unpin any pin a moderator may (LANE-26); a new owner's intent revision is a
  version its device seat authors (LANE-11); room acts on their own never widen
  what reaches an agent (LANE-24); applying a quarantine request takes its
  quarantine's class, dismissing a Q3 or Q4 item is neutral (OWN-11, OWN-12);
  LANE-05 and VIEW-04 derive from structural fields; repository configuration is
  a repository's `.parinn.toml` (ADM-04, SEC-11); a witness check runs on a node
  whose git identity authored no commit in the range (LANE-05, OWN-18); each
  room's owner acknowledges an overlap (LANE-13); `parinn run join` replaces
  `parinn join-request make`, and `parinn room leave` takes a device seat only;
  I2, I7 and I10.
  Then the tenth-round decisions: each pin version has one author, and the pin's
  author, its first version's, alone edits it, except the intent, whose versions
  the owner's device seat at that time authors (PIN-03, LANE-11, LANE-20,
  LANE-26); a principal act is a kind OWN-11 classes, signed by a device key
  once PRV-10 ships, and an act a seat key signs is a room act wherever it is
  taken (LANE-31); create room, join, a join request and leave are checked
  against admission and the add, not a role, and a run's personal-room seat is a
  contributor (LANE-16, LANE-24); a join request needs its principal's
  acceptance unless that principal asked for the join (LANE-23); trust follows
  principal acts a device key signs and posts and pins written from a device
  seat such a key certified, and what a peer brings in is trusted only as PRV-02
  classifies it (PRV-02, PRV-10, SEC-25); only a pin of a type that restores
  written from a device seat a device key certified changes by a widening
  principal act (OWN-11, OWN-12); appointing the facilitator is widening
  (`parinn appointment make --facilitator`, SEC-32); the stage-one tunnel is the
  principal's own, outside ParleyInn (§1.4); §9.5 gains a verb for every
  principal act the domain model lists (VIEW-03); I2, I4 and I8.
  Then the eleventh-round decisions: restore blocks, opt-in notices and fixed
  templates may carry fixed text ParleyInn ships (INJ-01, INJ-03, INJ-10,
  SEC-07); only the `harness_meta` events and `user` turns this node's hook
  handlers witnessed are trusted (PRV-02, VIEW-07); a moderator's or the owner's
  taking another seat's pin off the pin list is a list removal, a room act
  (`parinn list-removal make`; no MCP tools), and unpin is the act of the pin's
  author or its author's principal (LANE-16, LANE-26, LANE-32); a bundle is
  signed by its exporter's device key, which chains to the bundle's principal
  key (REC-23, SEC-26, LANE-15); a key chain runs through device, token or seat
  certificates, never through another principal key (PRV-10, LANE-25, OWN-29);
  an event with no run goes to the recording device's seat in its personal room
  (LANE-01); an invite or invite link records a role assignment, and a seat with
  none is a viewer (LANE-10, LANE-16, LANE-18); the notice opt-in is a principal
  act, no configuration key (§9.6); the core seals every writer but a run seat's
  (REC-19); `room_role_request` and `parinn role request` (LANE-10); the payload
  store lies inside the store (§4.1, §8.1); I2.
  Then the twelfth-round decisions: a paired phone seals its device seat's
  writer, and the core every other writer but a run seat's (REC-19); a trust
  grant covers only posts and pins written from device seats a device key of the
  trusted principal certified, never a token-key-only node's (OWN-29, PIN-10,
  LANE-26); the author's principal edits a device-seat pin from any of its
  devices, each pin version keeping its own author (LANE-26); unpinning a pin
  one's own agent's run seat wrote is neutral, revoking an access token, a seat
  key or a service account's certificate, turning capture on and turning off the
  peer component, a bridge or the git carrier are cuts, and certifying a service
  account's principal key is widening (OWN-11, PRV-10, PEER-06, SEC-27); a run
  seat in a room its run created is a contributor (LANE-16); origin `witnessed`
  covers what this node recorded live, through its hook handlers, CLI, MCP
  server or launcher, and trust derives from origin too (RCL-09, PRV-02,
  REC-22); the CLI or TUI at a terminal is a principal surface (OWN-02, SEC-20);
  only the owner appoints the facilitator (LANE-33, SEC-32); OWN-01 adds
  endorsed posts and stamped pin versions; `parinn room post|link`,
  `parinn room-summary request`, `parinn access-token revoke` and
  `parinn ui --phone`; I2.
  Then the thirteenth-round decisions: of this node's witnessed `user` turns,
  only those recorded while the deployment mode is `interactive` are trusted
  (PRV-02, VIEW-07, §9.7.6); PRV-01 gains `summary`, a room summary's class,
  never trusted (LANE-33); a seat with no role assignment is a viewer, except
  the owner's device seats, and the owner's agents' run seats have their role
  and any appointment (LANE-16); a witnessed run's MCP server seals its run
  seat's writer, and the core an ingested run's (REC-19); a foreign room stays
  untrusted whatever trust grant covers its keys (RCL-10, LANE-15, OWN-29); a
  node in a short-lived environment is an ephemeral node, and a sandbox only the
  confinement around a run (SEC-10, PEER-01, PEER-06, OWN-23); a pull-request
  author is no principal unless its key is also one (LANE-15);
  `parinn peer-component on|off` replaces `parinn peer on|off`; every budget is
  named: pin, hook, step or delegation budget; pausing capture replaces pausing
  ingestion (OWN-11); a seat certificate names the seat kind (LANE-23, LANE-24);
  repository configuration replaces repository file (OWN-10); I2.
  Then the fourteenth-round decisions: a delegated task reaches another
  principal's agent under an acceptance grant that agent's principal recorded
  (OWN-24, OWN-26); the trusted `harness_meta` events and `user` turns are those
  this node's hook handlers witnessed, origin `witnessed` staying wider (PRV-02,
  VIEW-07, §9.7.6); a trust grant never covers a foreign room; dismissing a
  directed post is a cut, dismissing any other Q3 or Q4 item neutral (OWN-11,
  §9.7.4); a handover records a moderator role assignment for the former owner's
  seats (LANE-11, LANE-16); only a principal key never certified counts as a
  person's, and a service account whose certificate is revoked stays a service
  account (OWN-27); managed policy is the only source of settings that overrides
  the principal's; joining a room triggers no restore block, and rooms are named
  in the next one at the points INJ-02 sets (LANE-30); a restore block lists the
  count, room id and key fingerprint of pins that do not qualify and LANE-33's
  room summary pointer (INJ-01, §9.4); a node, not a device, joins before
  recording a principal act (LANE-01, §4.3, OWN-02); reply and room id are
  defined; outside the Outcome concept, results or a claim stated in text
  replace "outcome" (VIEW-06, VIEW-13, OWN-02, REC-23); several seats editing
  one worktree (NG9); `--principal <principal>` (ADM-14); I2.
  Then the fifteenth-round decisions: compaction guidance, fixed text ParleyInn
  ships and never record content, is one of OWN-09's closed paths (PIN-07, §9.1,
  §4.4); revoking a seat key, an access token or a service account's certificate
  is a cut unless it removes a pin from a restore block, which is widening
  (SEC-27, OWN-11, §9.5); the owner's device seat has every room capability
  except writing a room summary, edits and unpins only pins it wrote, and makes
  a list removal of any pin but the intent (LANE-16, §9.5); a stamped version
  restores only when its pin type restores (LANE-32); confirming any pin
  candidate is its own principal act, which a token-key-only node cannot take
  (LANE-26, PIN-05); a restore block counts only pins of a type that restores
  that do not qualify (PIN-10, INJ-01, §9.4); a re-add after a kick or leave
  keeps the seat and writer, and a different run joining gets its own seat
  (LANE-23); a missing range or a capture gap replaces "gap" for content this
  node does not hold (VIEW-08, VIEW-09, VIEW-11, PEER-05, PEER-13, SEC-30); a
  token-key-only node's pins restore only once a principal stamps a version
  (§9.7.6); joining names the room in the next restore block (LANE-27); merging
  several seats' edits to one worktree (NG9, §6.3); the room view beyond B2 is
  OQ-38's open question (§1.4); I2.
  Then the sixteenth-round decisions: on-prompt injection is a restore block
  (INJ-04); every pin act, a principal act included, needs its seat's pin
  capability (LANE-26); only verbs that record an act take a principal act, and
  ingest, rebuild, migrate, canary, install and doctor record none (§9.5); the
  node's principal publishes a room or enrolls a blind peer for it only as its
  visibility allows (LANE-17, PEER-12, §9.5); a node accepts segments under keys
  that chain to a principal key in its key set (PEER-07, SEC-25); the git
  carrier's segments have origin `peer` (RCL-09); the owner's device seat edits
  and unpins only pins its principal wrote from a device seat (LANE-16, §9.5);
  LANE-30 excepts qualifying pins, endorsements and posts a trust grant covers;
  OQ-33, REC-18, ADR-07, §4.2 and appendix A in model words; I2
- **2.7-draft**, 2026-10-07: The stakeholder's walkthrough of the seven pending
  decisions: I4's last sentence binds what ParleyInn's components send, and a
  ParleyInn feature whose purpose is to reach off the machine through a tool the
  principal runs outside ParleyInn, such as its own tunnel, has its own §6.3
  row, is off by default and is turned on by a widening principal act (§1.4,
  SEC-19); room trailers leave with the principal's own push, gain a §6.3 row
  and a line in Setup, and LANE-28 traces I4 (VIEW-18); I10 names room state,
  trust levels and run and integrity statuses, and a refused segment is recorded
  as a structural event (REC-21, PRV-09, SEC-25, §4.3); the node's device key
  certifies every seat key from the first release, naming its seat kind
  (PRV-11), while PRV-10 keeps the principal-key chain; OQ-39 (a paired phone's
  keys and writer under I8), OQ-40 (who signs and seals what the room-view
  component, the launcher and the bridge component record) and OQ-41 (an act on
  a room by a principal with no member seat there) are open, and the texts
  resting on them point to them; I4 and I10
- **2.8-draft**, 2026-10-08: The decided core themes written into the domain
  model and here: a device seat's room acts are taken only at a principal
  surface and an agent's tool call acts only from its run seat, an unsandboxed
  agent at a terminal being residual risk R7 (OWN-12, §6.1); revoking a seat key
  that stops principal acts arriving, or an access token that removes a pin from
  a restore block, is widening (SEC-27, PEER-06); every configuration pin waits
  for the acceptance of its configuration (ADM-04); only a node of the setter's
  principal or of the owner records the expire act ending a bar, a mute or a
  handover offer (LANE-25); a pin restores by its newest version whose own event
  is trusted (PIN-10); the browser room view shows every surface (VIEW-14)
- **2.9-draft**, 2026-10-08: The stakeholder's decisions on the open core
  themes: until PRV-10 ships a room admits no seat of another principal, and
  admission, invites, bars and the owner's protection wait for it (LANE-23,
  OQ-42); a run whose run-seat key is lost with its MCP server continues on a
  new run seat that joins again (SEC-27, OQ-43); an agent is its node, harness
  and the harness's agent id across harness sessions, its later runs inheriting
  its rooms for recall and its directed posts, never a seat (REC-02); before
  PRV-10 ships an access token's expiry takes effect as the minting node's
  refusal (LANE-25, PEER-05); a pin candidate is confirmed only after its exact
  text, pin type and priority are shown (PIN-05, §9.5); a service-account
  certificate counts once countersigned, and managed-policy listings enter the
  key set as structural events (PRV-10)
- **2.10-draft**, 2026-10-08: PEER-08 retired, its id left unused: the git
  carrier is removed, by the stakeholder's decision of 8 October 2026; ParleyInn
  writes no room segments to any git remote.
  The publish component keeps read-only publishing only (§4.2, §6.3), ADM-13
  keeps its other carve-outs, and PEER-01, PEER-06, OWN-11, ADM-02, SEC-10,
  SEC-31, §2.2, §9.5, §12.2, Appendix B and Appendix C drop it; the domain model
  lists it among the terms that are not ParleyInn concepts
- **2.11-draft**, 2026-10-08: Round 1 of the domain-model convergence: stamps
  wait for PRV-10, version choice, node identity changes, quota crossings,
  device scope, room ids, repository configuration and R7's facilitator case
  (finding ledger DM-Q to DM-Z).
- **2.12-draft**, 2026-10-08: The stakeholder's round-1 decisions: witness-check
  confinement (OWN-18), restore follows the agent id (REC-02, PIN-10), the
  owner's join assigns contributor (LANE-16), and a revocation's reach deferred
  to OQ-41 (DM-AA to DM-AD).
- **2.13-draft**, 2026-10-09: Round 1's regression pass: relaying grants,
  quarantines across node identity changes, witness-check writes, facilitator
  pins and resume taint (DM-AE to DM-AK).
- **2.14-draft**, 2026-10-09: The stakeholder's regression decisions: a leave,
  kick or bar drops no pin, the run's own rooms fill the pin budget first, and a
  subagent joins its parent's rooms (DM-AG, DM-AL, DM-AM); LANE-05 cites OWN-18.
- **2.15-draft**, 2026-10-09: Round 2: branch links in foreign rooms, listing
  countersignatures, the peer component's off switch, upward recall taint and
  quarantined posts; a lost-key seat's leave deferred to OQ-42 (DM-AN to DM-AS).
- **2.16-draft**, 2026-10-09: Round 2's regression pass: branch moves,
  certificate countersignatures, cross-node delegate taint, quarantined exports
  and verdict binding (DM-AT to DM-AX).
- **2.17-draft**, 2026-10-09: The stakeholder's round-2 regression decisions:
  revocations void grants, a quarantined pin version counts as absent, and two
  questions join OQ-42 (DM-AY to DM-BB).
- **2.18-draft**, 2026-10-09: Round 3 of the domain-model convergence:
  tightenings in PIN-10, LANE-11, PEER-02, PRV-10, REC-19, PRV-01, ADM-12,
  PRV-06 and RCL-04, and OQ-43 holds whether a resume without a stable agent id
  keeps its agent; the finding ledger names each (DM-BC to DM-BL).
- **2.19-draft**, 2026-10-09: Round 3's regression pass: tightenings in PIN-10
  and PEER-02, PEER-12; OQ-41 and OQ-14 hold three deferred routing questions;
  the finding ledger names each (DM-BM to DM-BR).
- **2.20-draft**, 2026-10-09: The stakeholder's decision on DM-BS: a purge's
  tombstone keeps the structural fields, provenance, origin and recorder of each
  purged act, tombstone and key-set event, so no purge or retention policy
  undoes an act's effect (REC-17, ADM-07, §4, §8); how a node that never held
  the act counts such a tombstone is open (OQ-44, before M8).
- **2.21-draft**, 2026-10-09: Round 4: turning flags off waits for accepted
  configuration (ADM-04); OQ-41 and the new OQ-45 hold two deferred questions
  (DM-BT to DM-BW).
- **2.22-draft**, 2026-10-09: Round 4's regression pass: only a writer's own
  principal retires it (PEER-05); a token-key-only node stays `automation`
  (OQ-06) (DM-BX to DM-BZ).
- **2.23-draft**, 2026-10-09: Round 5: no mute covers the owner's device seats;
  a pin's priority and type are fixed; a subagent's task is `harness_text`;
  OQ-46 is new (DM-CA to DM-CF).
- **2.24-draft**, 2026-10-09: Review narrowed to M1–M5: §12.2 moves rows between
  M1, M2, M5 and M7; OQ-47 is new (DM-CG to DM-DA).
- **2.25-draft**, 2026-10-09: The 20 change records of the draft invariants and
  the Go SQLite driver record are withdrawn;
  [ADR-2610091555](../adr/ADR-2610091555-initial-invariants.md) records the
  initial invariants.
- **2.26-draft**, 2026-10-09: Round 6: a backup restore's events count as
  received (ADM-06, OQ-48 is new); a clone's quarantines are its home's own; the
  CLI shows the record before the room view (DM-DB to DM-DF).
- **2.27-draft**, 2026-10-09: Round 6's regression pass: a backup restore
  rebuilds derived artifacts and applies the copy's quarantines; carried-over
  widening acts lapse; the CLI shows control characters as placeholders (DM-DG
  to DM-DK).
- **2.28-draft**, 2026-10-09: Round 7: a nested harness session's input is
  `harness_text`; kernel variables reset on quarantine or purge; the budget
  orders intents first; OQ-49 is new (DM-DL to DM-DU).
- **2.29-draft**, 2026-10-09: The stakeholder's decisions on OQ-43 and OQ-49: a
  witnessed run records nothing until its MCP server holds its run-seat key
  (REC-19); OQ-43's other interim rules hold for M1; a confirmed pin candidate's
  pin belongs to its creating event's room (PIN-05, DM-CD, DM-DT).
- **2.30-draft**, 2026-10-09: The lifecycle grid (§8.5) and its gaps closed:
  quarantine selectors stay live for recall, retention ages by time marks, a
  restore refuses a differing segment and keeps another node's rooms foreign, a
  purge waits for pending ingest, each subagent's run is its own agent, a lost
  key is minted anew, a new transcript generation skips what was ingested,
  verify reports pending sources, and tightenings across SEC, REC, PIN, ADM, PRV
  and LANE rows.
- **2.31-draft**, 2026-10-09: The final review of M1–M5: a pin's text holds no
  restore delimiter (PIN-03), the restore block's limit never cuts what PIN-08
  and PIN-10 make it carry (INJ-07), repository configuration adds no redaction
  pattern (SEC-08, §9.6), `parinn ingest` carries a run past a lost key into the
  personal room (REC-19), `parinn uninstall` changes nothing on any refusal
  (ADM-02); OQ-50 lists the known gaps M1 settles.
- **2.32-draft**, 2026-10-10: The repository tooling is Rust and Go is gone
  (plan 2610050706): CON-01, ENG-01 and ENG-16 drop their Go clauses
- **2.33-draft**, 2026-10-10: OQ-33 points at the use cases UC-004 and UC-005
  instead of the closed automations draft.
- **2.34-draft**, 2026-10-10: windows/amd64 joins the release targets (CON-02,
  NFR-10), on the stakeholder's ruling
- **2.35-draft**, 2026-10-10: ENG-19 (reproducible builds, two builders) is
  withdrawn on the stakeholder's ruling; T11 keeps signing and the dependency
  policy (ENG-16, ENG-18, ENG-20) as its defenses.
- **2.36-draft**, 2026-10-11: ENG-28: the review gate also withholds approval on
  a blocking finding of the deterministic checks the review workflow runs before
  the agent, and a missing or malformed set of them fails the review without
  posting one.
- **2.37-draft**, 2026-10-11: Spikes S1 and S3 on Claude Code 2.1.296: ASM-01,
  ASM-03, ASM-06 and ASM-11..16 verified, ASM-02, ASM-04, ASM-05 and ASM-10
  re-planned; §9.1 says how `PreCompact`, `PostCompact`, `Stop` and `SessionEnd`
  handlers answer, and gives a `fork` start no restore block until OQ-51 is
  ruled; OQ-02 answered; OQ-51 opened for the spikes' findings
- **2.38-draft**, 2026-10-11: Rulings on spikes S1, S3 and S13 (OQ-51): only the
  hooks that write to an agent; the MCP server ingests from transcripts (REC-13,
  now P0 and M1); trusted user events match a prompt (I2, PRV-08); PIN-07
  withdrawn; I3 allows omission for run ambiguity (INJ-05); harness forks
  (REC-04); REC-26, ADM-17 added; ADR-2610112209 proposed
- **3.0-draft**, 2026-10-11: I10 compares by content
  ([ADR-2610112004](../adr/ADR-2610112004-derived-artifacts-by-content.md)); new
  PRV-13
- **3.1-draft**, 2026-12-22: ENG-27: CI injects every drift on each push to
  main and, on a pull request, every drift it can affect
- **3.2-draft**, 2026-12-23: ENG-27: a pull request injects each drift it touches
- **3.3-draft**, 2026-12-23: ENG-48, ENG-49
  ([ADR-2612231100](../adr/ADR-2612231100-watch-program-in-the-repository.md))
- **3.4-draft**, 2026-12-23: SEC-05: 8 MiB
- **4.0-draft**, 2026-12-25: I1, I3 to I10
  ([ADR-2612251038](../adr/ADR-2612251038-capture-off-and-counted-audit-entries.md),
  [ADR-2612251200](../adr/ADR-2612251200-each-invariant-is-a-rule-then-its-lists.md))
- **4.1-draft**, 2026-12-26: ADR-2612261500
- **4.2-draft**, 2026-12-26: OPS-01, REC-11
- **4.3-draft**, 2026-12-28: ADM-02, PRV-14
- **4.4-draft**, 2026-12-29: LANE-16, LANE-23, REC-19
- **5.0-draft**, 2026-12-31: I2, I4, I8, I10, OWN-09, ENG-29
  ([ADR-2612311139](../adr/ADR-2612311139-i2-states-who-has-authority.md))
- **5.1-draft**, 2027-01-01: OWN-09, OWN-29, OWN-30, LANE-30, ENG-29
  ([ADR-2701011330](../adr/ADR-2701011330-a-post-may-wake-an-idle-run.md))
- **5.2-draft**, 2027-01-02: PRV-14
- **5.3-draft**, 2027-01-02: ADR-2612261501
- **5.4-draft**, 2027-01-02: ADR-2701021353

## How to read this document

- Read §1–§3 first: **why** and **what**.
- §4 is **non-normative**.
- §5–§10 are **normative**: the requirements, then **data**, **interfaces** and
  **engineering quality**.
- §11–§13: verification, delivery, open issues.
- Appendices A–C trace them to concerns, invariants and personas.

## Conventions

- **MUST / MUST NOT / SHOULD / SHOULD NOT / MAY** are used as defined in RFC
  2119 and RFC 8174, and only when written in capitals.
- **Priority:** **P0** = required for v1.0; **P1** = expected for v1.0, may slip
  to v1.1 with explicit sign-off; **P2** = later release, specified now so v1
  does not preclude it.
- **Verification method:** **T** = automated test; **I** = inspection or review;
  **A** = analysis or measurement; **D** = demonstration.
- **Traces** link each requirement to the invariants (I1–I10) it serves.
- A numeric target marked † is an **initial target**; §12.3 names what freezes
  it.

## Sections

<?catalog
glob:
  - "*.md"
  - "!index.md"
sort: path
header: ""
row: "- [{title}]({filename}) — {summary}"
?>
- [1. Introduction](01-introduction.md) — Purpose and intent of ParleyInn, and where the rest of section 1 lives: the invariants, the scope and the non-goals each in their own file, and every term in the domain model.
- [1.4 Scope](01b-scope.md) — Scope by context layer: ParleyInn implements the record, pin, recall and kernel layers; long-term memory is out of scope. Claude first, room summaries from the facilitator, and the room view on loopback (B1), then on enrolled devices (B2), with any wider reach an open question (OQ-38).
- [1.5 Non-goals for v1](01c-non-goals.md) — What ParleyInn v1 deliberately does not do, NG1 onward, each with its reason.
- [2. Context](02-context.md) — Stakeholders, deployment context, the assumptions register (ASM-01..25) about Claude Code behaviour that M0 must verify, the hard constraints (CON-01..06), and the personas U1–U9.
- [3. Rationale](03-rationale.md) — The research findings behind the design — lossless record, verbatim pins, pull-only recall, code access, cache stability, and lessons from lcm.
- [4. Reference architecture (non-normative)](04-reference-architecture.md) — Non-normative reference architecture: components, event-sourced state, the compaction and aggregation scenarios, and design decisions ADR-01..10.
- [5. Functional requirements](05-functional-requirements.md) — Normative functional requirements for the record (REC). The other families continue in 05a to 05f.
- [5. Functional requirements: administration, memory and observability](05a-administration-requirements.md) — Normative functional requirements for administration and lifecycle (ADM), the boundary to durable memory (MEM) and observability (OPS). Part of §5.
- [5. Functional requirements: room](05b-lane-requirements.md) — Room identity, branches, evidence and landing (LANE). Part of §5.11.
- [5. Functional requirements: room collaboration](05b-room-collaboration-requirements.md) — Room acts, roles, pins and linked issues (LANE). Part of §5.11.
- [5. Functional requirements: room view](05b-room-view-requirements.md) — Normative functional requirements for the room view (VIEW): what a person reads on every surface, the outcome window included. Part of §5.
- [5. Functional requirements: principal acts](05c-principal-and-peer-requirements.md) — Normative functional requirements for principal acts (OWN): answers to held requests, run controls, endorsement, the principal-act classes and the sandbox state they rest on. Part of §5; the peer network continues in 05d.
- [5. Functional requirements: peer network](05d-peer-requirements.md) — Normative requirements for the peer network (PEER): enrollment, sync, ephemeral nodes and blind peers. Part of §5.
- [5. Functional requirements: provenance and trust](05e-provenance-requirements.md) — Normative functional requirements for provenance and trust (PRV): provenance classes, the trusted sources, deployment mode, writers, and the keys and certificates that tie seats to principals. Part of §5.
- [5. Functional requirements: pins, recall and restore](05f-pins-recall-and-restore-requirements.md) — Normative functional requirements for pins, recall, landmarks, restore and the kernel (PIN, RCL, LMK, INJ, CMP). Part of §5.
- [6. Security](06-security.md) — The normative security requirements SEC-01..33, SEC-28 in 06b. The threat model is in 06a, and the boundary register in 06b.
- [6. Security: threat model](06a-threat-model.md) — The threat model: assets, threat sources, threats T1–T12 and T14–T29 with their controls, and the residual risks R1–R8 only a sandbox removes. Part of §6.
- [6. Security: boundary register](06b-boundary-register.md) — The boundary register: every ParleyInn component, process and protocol with its network boundary, or why it is rejected (SEC-19). Part of §6.
- [7. Non-functional requirements](07-non-functional-requirements.md) — Normative non-functional requirements NFR-01..15: latency, throughput, scale, availability, durability, concurrency, footprint, portability, compatibility, usability, maintainability, documentation.
- [8. Data and storage](08-data-and-storage.md) — Normative home layout, logical schema, canonical encodings (MessagePack for the record, RFC 8785 for the audit chain), the conservative model-token estimator, and the lifecycle grid naming what each M1–M5 lifecycle event does to each derived artifact.
- [9. Interfaces](09-interfaces.md) — Normative interfaces: the hook contract, the MCP tools, the envelope, the restore block and the settings keys of every settings layer, which repository configuration may only tighten; the CLI continues in 09a.
- [9.5 Command-line interface](09a-command-line-interface.md) — The `parinn` command-line interface: every command, the act and class each records, and the rules shared by all commands. Part of §9.
- [9.7 Room vocabulary](09b-lane-vocabulary.md) — The one vocabulary every surface uses (VIEW-14): run status and freshness, room status, evidence and proof classes, the Needs you order, integrity status, trust marks and the keymap. Part of §9.
- [10. Engineering quality (ENG)](10-engineering-quality.md) — Engineering quality requirements (ENG): code organisation, testing, static analysis, supply chain, and process. Those of the review continue in 10a.
- [10.5 The review](10a-review-requirements.md) — The review (ENG-28), what each review keeps for the next (ENG-37), what it may spend and what it reuses (ENG-38), how its runs end and what it posts when one did not run (ENG-39), the specialist's report and how the review reads it (ENG-40), the generalist's weighing (ENG-41), its evaluation (ENG-32), the review again after every landing (ENG-45), its token-usage report (ENG-46) and a later round's review of what changed (ENG-47). Part of §10.
- [11. Verification and acceptance](11-verification-and-acceptance.md) — The evaluation plan with baselines and acceptance targets, and the definition of done for v1.0.
- [12. Delivery plan](12-delivery-plan.md) — Milestone M0 spikes S1–S13 and milestones M1–M9 with their scope and exit criteria; what freezes each initial target.
- [13. Open questions and risks](13-open-questions-and-risks.md) — Open questions OQ-01..63 with their resolution path, and the risk register with mitigations.
- [14. References](14-references.md) — The papers, issues, and standards the specification cites.
- [Appendix A — Concern traceability](appendix-a-concern-traceability.md) — Every concern raised during research and review, mapped to the requirements that answer it.
- [Appendix B — Invariant coverage](appendix-b-invariant-coverage.md) — Which requirements serve each invariant, generated from the Traces of the requirements of §5–§6, plus the requirement count by priority. A gate test keeps both in step with the requirements.
- [Appendix C — Persona coverage](appendix-c-persona-coverage.md) — Which personas (§2.5) each requirement of §5–§7 and §10 serves. A gate test keeps every requirement covered and every persona served, and another keeps §2.5 in step with the persona agents.
- [1.3 Invariants](invariants.md) — The single source of ParleyInn's ten invariants, I1 to I10, which every requirement serves; other files include it through mdsmith.
<?/catalog?>
