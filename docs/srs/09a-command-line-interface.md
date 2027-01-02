---
title: "9.5 Command-line interface"
summary: >-
  The `parinn` command-line interface: every command, the act and class
  each records, and the rules shared by all commands. Part of §9.
---
# 9.5 Command-line interface

- `parinn hook <hook>`: The hook handlers' entry point (reads stdin)
- `parinn mcp`: MCP server (stdio), one per harness session, serving its runs
- `parinn kernel-worker`: Kernel child process (internal)
- `parinn install [--scope user|project] [--preview] [--yes]`: Fallback
  installation (ADM-02), recording only any risk acceptance made through it
  (OWN-22; widening) and, at ParleyInn's first start on the node, the personal
  room's create room act
- `parinn uninstall [--purge]`: Fallback uninstallation (ADM-02), at a terminal
  (OWN-12), recording the widening act turning capture off (OWN-11) before it
  removes the hook registrations; `--purge` offers a recorded purge with
  tombstones (ADM-07; widening)
- `parinn status [--line]`: Health, store locations and counters; `--line`
  prints the harness strip's status line (§6.3)
- `parinn stat list`: Stats, as `stat_list` reports them
- `parinn doctor [--fix]`: Read-only diagnosis, reporting the executable each
  installed command resolves to (ADM-17), a recovery key that is missing,
  cannot be read or does not match (OPS-03), an audit log that ends in an
  unfinished entry (OPS-02), each principal act still owed its audit entry
  (OPS-07), each purge under a retention policy still owed one (ADM-07),
  each residue of a pending purge (SEC-31) and whether the audit log lacks an
  entry for a transcript source whose consumed-prefix hash a purge could not
  recompute (SEC-31); `--fix` shows each change before applying it
- `parinn licenses`: Print the third-party license texts embedded in the core
  executable for its release target (ENG-31); read-only, opens no store
- `parinn counter ack`: Acknowledge counters (OPS-03); neutral
- `parinn ingest [--all | --path P]`: Manual ingestion; `--path` to a path
  outside the transcript roots records, at a terminal (OWN-12), a principal act
  (OWN-11, REC-22, SEC-18; widening)
- `parinn capture on|off|pause`: turn this node's capture on (a cut), or turn it
  off or pause it (widening) (OWN-11)
- `parinn event search|expand [<range>]`: The principal's search and expand,
  with the envelope and limits of `event_search` and `event_expand`, a search's
  scope selected on every search: a run, a room, every one of the principal's
  rooms, or a foreign room named in the call (VIEW-09)
- `parinn landmark list`: The principal's list of every span of each run
  recorded under this node's device key or one it replaced (LMK-01, REC-24), a
  closed one with its landmark (LMK-02): ids, counts and structural fields
  alone, so in no envelope (RCL-04)
- `parinn pin add|edit|unpin|list`, `parinn list-removal make <room> <pin>`: Pin
  management: add a pin, edit a pin (a new pin version, which keeps its own
  author; only the pin's author, its first version's, edits it, or for a
  device-seat pin its author's principal from any of its devices whose device
  scope allows it, the intent excepted, LANE-20), unpin it, take another seat's
  pin, never the intent or a verdict, off the room's pin list without unpinning
  it (`parinn list-removal make`, a list removal by a moderator's or the owner's
  device seat), list pins and pin candidates.
  Adding, editing or unpinning the principal's own pin of a type that restores,
  written from a device seat a device key certified (before PRV-10 ships, this
  node's own device seat), is a widening principal act that still needs its
  seat's pin capability, and unpinning a pin its own agent's run seat wrote a
  neutral one; the same verbs on its device seats' other pins, a token-key-only
  node's included, a verdict excepted (OWN-27), and every list removal are room
  acts.
  No room act changes any restore block: every stamped version keeps restoring
  to its stamper's agents until the stamper unstamps it, and a device-seat pin a
  list removal took keeps restoring to every agent it restored to until its
  author's principal unpins it, each raising a Needs you item, audited (PIN-01,
  PIN-04, LANE-26, LANE-32, OWN-11, OWN-12)
- `parinn pin stamp|unstamp <room> <pin> <version>`: stamp one pin version, by a
  principal with a seat in the room, after showing its exact text, type,
  priority, author and key fingerprint (widening), or withdraw one's own stamp,
  a cut, since it withdraws only one's own trust; until then a stamped version
  of a type that restores keeps restoring to one's own agents after any edit or
  unpin, and one of a type that does not restore never restores (LANE-32)
- `parinn pin-candidate confirm|dismiss <pin-candidate>`: show a pin candidate's
  exact text, pin type and priority, then confirm it, its own widening principal
  act, which a token-key-only node cannot take, that makes it a new pin the
  principal's device seat authors or, for an intent or a criterion, which only
  the owner confirms, a new version of the room's intent pin, authored by the
  owner's device seat; the room that pin or version will belong to is shown with
  the text; or dismiss it, a neutral principal act (PIN-05, LANE-20, OWN-11)
- `parinn quarantine add|release|list|show [<selector>] [--reason <text>]`,
  `parinn quarantine-request apply|refuse <quarantine-request>`: Quarantine
  management by room, run, span, seat, writer, author, address range, time
  window, provenance, flag or derived artifact: `add` takes the class of the
  quarantine (widening when it removes a pin, a pin version or a landmark from a
  restore block, else a cut) and `release` is widening (SEC-12, OWN-11, OWN-12);
  applying a peer's quarantine request (`quarantine-request apply`, P2) takes
  the class of the quarantine it applies, and refusing one is neutral (PEER-11);
  `show` opens the forensic view of quarantined content (VIEW-11; neutral)
- `parinn audit [--flagged] [--since]`: Audit log queries
- `parinn recall-taint show --run R`: The run's recall taint, for the harness's
  policy hooks (SEC-13)
- `parinn verify [--room R]`: Integrity: chains, seals, the completeness of
  transcript sources, widening acts, and each derived artifact against a rebuild
  by canonical digest, never printing one (ADM-08)
- `parinn rebuild`: Rebuild every derived artifact; determinism (ADM-08)
- `parinn head-receipt make|check`, `parinn purge-receipt check`: make a head
  receipt or check one (VIEW-10, SEC-27), or check a purge receipt (SEC-33)
- `parinn result-receipt plan|make|check`: work out the checks a result
  receipt for a commit needs from the default branch's list of checks, starting
  none; sign the result receipt of the own-check results and review outcome
  recorded for it; or check one with no network (ENG-42, ENG-44). `plan` and
  `make` take `--checks PATH`, the list of checks they read, and each planned
  command carries that path; REC-27's handler reads the list at it from the git
  objects of the default branch's tip, as a path relative to the repository's
  top level with no part empty, `.` or `..`, and any other path leaves the
  match `unknown`
- `parinn backup create|restore`: Create a backup, with no seat, device, token
  or at-rest key, or make a backup restore, a widening act (ADM-06)
- `parinn migrate`: Segment and schema migration (ADM-05)
- `parinn purge
  --room|--run|--seat|--writer|--author|--range|--before|--provenance|--principal
  <principal>`: Deletion with tombstones (ADM-07, ADM-14); widening
- `parinn purge-request make|apply|refuse <room>`,
  `parinn erasure-request apply|refuse <erasure-request>` (P2): send the room's
  owner a purge request for events the principal's own seats wrote (neutral), or
  apply one, by the owner (widening), or refuse it (neutral) (SEC-30); or apply
  a peer's erasure request, by the principal of the node it reached (PEER-11;
  widening), or refuse it (neutral)
- `parinn export --trusted-only` (P1): write the trusted-only JSONL export
  (ADM-12), a widening principal act that passes SEC-26's review step
- `parinn export --bundle|--rendering`,
  `parinn bundle publish|unpublish <room>`, `parinn publish-component on|off`
  (P2): bundles and renderings (a room rendered for people to read, with no keys
  or commitments), or publish a room's bundle through the publish component (B3)
  to a host the node's principal names, only as the room's visibility allows
  (LANE-17; widening), or stop publishing it (a cut); `publish-component on`
  records through the CLI the widening act turning the publish component (B3)
  on, whose own entry point runs only while that act stands, and `off` the cut
  turning it off; every export and every publish is a widening principal act
  under SEC-26
- `parinn import <file|ref>`: import a room bundle (REC-23)
- `parinn canary`: The canary: writes a canary event through the hook path,
  recalls it through the MCP server and exits non-zero on failure (OPS-04)
- `parinn room list [--needs-you] [--json]`: Fleet; TUI on a terminal; each live
  run names its worktree path and controlling terminal
- `parinn room create <title> [--issue <host/repository/issue>]`: create a room
  the principal owns; the create room act, the first act of the creating device
  seat's writer, is that seat's add (LANE-35); `--issue` shows the exact issue
  and destination, then adds a separate issue link room act without importing
  content or setting the intent (LANE-34)
- `parinn room show <room> [--address <address>]`,
  `parinn comparison show <room> <branch> <branch>` (P2): the Room page's
  Timeline, as a reduced client (VIEW-14), or the comparison of two branches the
  room names, choosing them a neutral principal act (VIEW-13)
- `parinn room ready|abandon <room>`,
  `parinn overlap acknowledge <room> <overlap>`: mark the room ready, by the
  owner or a principal whose device seat in the room is a moderator, or
  abandoned, by the owner (OWN-21), or acknowledge an overlap for the room, by
  its owner (LANE-13); each neutral
- `parinn room join <room>`: join with the principal's device seat, a join room
  act the principal takes at this principal surface, without admission when the
  principal has a member seat there; where it has none, asking for the join is a
  widening principal act (LANE-23, LANE-25)
- `parinn run join <run> <room>`: the principal's ask for a join, such as one
  ParleyInn suggested, for one of its runs; it refuses a subagent's run, which
  joins only under its main run's join; the MCP server of the run's harness
  session then records the run's join request, which needs no further
  acceptance, only the room's admission, and the joins of the run and its
  subagents; it lists each subagent of that harness session, with its seat in
  the room or why it has none, or that this cannot be read (LANE-23); widening
- `parinn join-request accept|decline <join-request>`: accept a join request one
  of the principal's runs made without its ask (LANE-23; widening), or decline
  it (a cut)
- `parinn room leave <room>`: leave with the principal's device seat there; a
  run seat leaves through `room_leave` (LANE-23)
- `parinn room invite <room> <principal-key> <role>`,
  `parinn invite-link issue <room> <role> [--expiry <t>]` (P2): invite a
  principal key with a role, or issue an invite link carrying a one-time access
  token, a role and an expiry (LANE-18), by the owner (LANE-10), each recording
  that role as the role assignment of every seat that chains to the invited
  principal key and joins under it, run seats included, a run seat as
  contributor where the role is moderator, which the review step shows
  (LANE-16); widening
- `parinn room set <room> title|labels|assignment <value>`: set the room's
  title, labels or an assignment, a room act of the owner's device seat or a
  moderator (LANE-09)
- `parinn visibility|admission|room-setting set <room> <value>`: by the owner, a
  widening principal act: set the room's visibility (LANE-17), its admission
  (`invite-only`, `allow <principal-key>` or `disallow <principal-key>`,
  LANE-23) or a room setting (LANE-31)
- `parinn role assign|revoke <room> <seat> [<role>]`,
  `parinn role request <room> <role>` (P2): assign a role, owner only (LANE-16;
  widening), or revoke a role assignment, owner only (LANE-16; a cut), or, from
  a viewer's device seat, send the owner a role request, a room act that enters
  the owner's Needs you as Q3 (LANE-10)
- `parinn appointment make|revoke <room> <seat> [--facilitator]`: appoint a run
  seat or another principal's device seat moderator, by the owner or by a
  principal whose device seat has the moderator role by role assignment
  (LANE-16, SEC-32), or, with `--facilitator`, a service account's device seat
  on its own node as the room's one facilitator, by the owner alone (LANE-33),
  each widening; or revoke the appointment, by its appointer or the owner
  (LANE-16; a cut)
- `parinn room kick <room> <seat> --reason <text>`, `parinn room bar <room>
  <principal-key> --reason <text> [--expiry <t>] [--note <text>]`: kick a seat,
  or bar a principal key and every key that chains to it (LANE-25)
- `parinn room unbar <room> <bar>`: lift a bar, by its setter where SEC-32
  permits, the setter's appointer or the owner (LANE-25)
- `parinn room mute <room> [<seat>] --reason <text> [--expiry <t>]`,
  `parinn room unmute <room> [<seat>]`: mute one seat or the whole room, with a
  reason and an optional expiry, or unmute it (LANE-16, LANE-25)
- `parinn room post|link <room>`,
  `parinn room present|pick <room> <presentation> [--branch <b>]`: write a post
  to the room's conversation from the principal's device seat (PRV-01), or
  record one qualified link, an issue link included (LANE-35, LANE-21, LANE-34),
  each a room act (LANE-01); put a presentation in the outcome window, by any
  seat with the present capability, or choose which one it shows, by a
  moderator or the owner; concurrent picks resolve by pick order (LANE-31,
  VIEW-22)
- `parinn room-summary write|request <room>`: write a room summary, a room act
  with provenance `summary`, never trusted, signed with the facilitator's device
  seat on the facilitator's own node, answering summary requests; the
  facilitator acts through no MCP tool (LANE-33); or send a summary request from
  the principal's device seat, a room act of any role (LANE-16, LANE-33)
- `parinn handover offer|accept|decline <room> [<principal-key>]`: offer a
  handover (the owner, even once every seat of its principal has left;
  widening), accept it (widening), which records a moderator role assignment for
  the former owner's device seats, or decline it (a cut) (LANE-11)
- `parinn successor name|withdraw|accept <room> [<principal-key>]`: name a
  successor (the owner, even once every seat of its principal has left;
  widening) or withdraw the named successor (the owner; a cut), accept
  succession (widening), or withdraw as successor (the successor; a cut)
  (LANE-11)
- `parinn room reject <room>`: reject a foreign room with a reason, recorded on
  the device seat in the personal room, naming the room (LANE-15); a cut
- `parinn trust-grant record <principal-key> [--room <room>]|revoke <grant>`:
  record a trust grant for another principal's key (widening), refused for a
  service account its certificate, or managed policy's listing, marks as
  relaying text others wrote, a listing without the mark counting as relaying,
  covering nothing once such a certificate or listing arrives after it, which no
  revocation or removal lifts, or once a revocation of any certificate of that
  key, or a removal of any listing of it, that it does not causally follow
  arrives, and showing a warning first for any other service account's key; or
  revoke one, a cut, since it withdraws only one's own trust (OWN-29)
- `parinn wake-grant record <principal-key>|--own-agents [--agents] [--room
  <room>] [--wake-limit <n>]|end <grant>`: let a principal's posts, with
  `--agents` its agents' too, or one's own agents' posts, wake one's Idle runs
  in every room, or with `--room` in that one only (widening), or end a wake
  grant, a cut (OWN-30)
- `parinn delegation-grant|acceptance-grant record|end`,
  `parinn delegation cancel <delegation>`: record a delegation grant (OWN-23)
  or, on the receiving node, an acceptance grant (OWN-26), each widening, or end
  one, or cancel one delegation, each a cut that stops every delegate it covers
  (OWN-25)
- `parinn needs-you list [--follow]|dismiss <item>`: Needs you queue; each held
  request names its room, worktree path and the harness's controlling terminal;
  `dismiss` dismisses a Q3 or Q4 item other than a directed post (neutral,
  §9.7.4); a directed post is dismissed only by `parinn post dismiss` (LANE-12)
- `parinn focus-set add|remove <room>`: add a room to the focus set or remove it
  (VIEW-05); neutral
- `parinn held-request answer <id> allow|allow-session|deny|reply`,
  `parinn permission-grant end <grant>`: answer a held request (OWN-12): allow,
  `allow-session` or reply, widening, or deny, a cut; answering a hand-off is a
  hand-back, widening (OWN-20); or end a permission grant (OWN-07; a cut)
- `parinn run steer|interrupt|pause|resume|stop <run>`: run controls, which the
  launcher (B1) carries out through the harness adapter's run part: steer and
  resume widening, interrupt, pause and stop each a cut
- `parinn post endorse|dismiss <post>` (P2): endorse a post, by a principal with
  a seat in the room, to one of the principal's own agents (OWN-08; widening),
  or dismiss a directed post (LANE-12; a cut)
- `parinn intent set|revise|show <room>`: set or revise the intent, by the
  owner, each revision a version the owner's device seat at that time authors, a
  new owner's after a change of ownership (a handover or a succession) included
  (LANE-11, LANE-20); widening, or show its versions
- `parinn verdict record <room> <criterion> met|not-met|needs-changes`: record a
  verdict as a `verdict` pin, by a person whose device seat in the room has the
  pin capability, a principal key never certified counting as a person's, and a
  service account whose certificate is revoked staying a service account; a
  verdict is never edited: that person's newer verdict on the same criterion
  supersedes it; recording or unpinning one is neutral (OWN-27)
- `parinn correction send <room> [--worktree-checkpoint <address>]`: send a
  correction, or retry from a worktree checkpoint (OWN-28); widening
- `parinn witness-check start <result>`: re-run the check a result rests on
  through the launcher, on a fresh checkout of its exact commit, by a node whose
  git identity authored no commit on the branch since it left its base, with
  network, local endpoints, `HOME`, the principal's home and writes outside the
  checkout denied, refused unless the platform can deny all of them, as a
  witness check (LANE-05), after showing the command's exact text and recording
  its confirmation (OWN-18); widening
- `parinn risk-acceptance show|record|withdraw`: show the residual risks open on
  this node, or record the principal's risk acceptance (widening) or withdraw it
  (a cut) (OWN-22)
- `parinn catch-up show [--since <point>]`: Catch up
- `parinn why <file>:<line>|commit <sha>`: hunk and landing-link chain
- `parinn open <address>`: print the URL a running room view opens at that
  address; opens nothing itself
- `parinn repository show|bind`: show a repository's identity, or bind it by
  hand or rebind it (LANE-02; widening)
- `parinn away-policy on|off [--room <room>]`: turn an away policy on or change
  it (widening), or turn it off (a cut) (OWN-07, OWN-11); turning one on offers
  to write a head receipt (VIEW-10)
- `parinn notice allow|opt-in|off <room>`: allow notices for the room, by the
  owner, or opt in to them for one's own agents, in that room or, with `*`,
  every room, the notice opt-in, which no settings key sets, each widening, or
  turn notices off, a cut (INJ-10, LANE-30)
- `parinn rule-level show|set`, `parinn configuration accept`: show or set rule
  levels (OWN-10), loosening a rule level widening and tightening one a cut, or
  accept the principal's configuration, recording its digest (ADM-04), widening;
  once a configuration turning the room-view component or the launcher off
  applies, it also records, at a terminal with nothing more asked, the cut act
  turning that component off
- `parinn ui [--print] [--phone]`, `parinn launch -- <harness>`: start the
  room-view component (B1) or the launcher (B1), each off until the principal's
  accepted configuration turns it on and running only while that acceptance
  stands (ADM-04, SEC-01); `--phone` issues the phone-scoped room-view secret of
  OWN-16 for a browser on the principal's phone, a widening principal act at the
  terminal, while plain `parinn ui` records no principal act
- `parinn peer-component on|off`, `parinn peer enroll|revoke|list` (P2): record
  through the CLI the widening act turning the peer component (B2) on, whose own
  entry point runs only while that act stands, or the cut turning it off; enroll
  or revoke a peer by key, widening, with an access token from
  `parinn access-token mint`, a blind peer for a room only as its visibility
  allows (PEER-12), or show each peer's state
- `parinn bridge on|off <bridge> <host>` (P2): enable the forge bridge, the CI
  bridge or the notification bridge for one host the node's principal names
  (SEC-28), or turn it off: enabling the first bridge turns the bridge component
  (B3) on, whose own entry point runs only while any bridge stands enabled, and
  turning the last off turns it off; enabling is widening, turning off a cut
- `parinn forge-issue import <room> <host/repository/issue>` (P2): take a
  room-specific widening forge import grant from the forge read credential owner
  after showing the exact issue, forge account and the room's current and future
  member scope; only then may the B3 bridge read and share issue items there
  (LANE-34, SEC-28)
- `parinn forge-issue stop <room> <host/repository/issue>` (P2): let only the
  issuing credential owner revoke the forge import grant as a cut; each node
  stops fetching and importing as soon as it records or applies revocation,
  while already shared events stay in the record (LANE-34)
- `parinn forge-import-grant record|revoke <room> --branch <repository-identity>
  <remote-url> <branch-name>` (P2): grant or revoke import of an exact linked
  branch and its associated pull-request state, reviews, protection and checks
  for one room, with the same credential-owner review, handle, member-seat and
  revocation rules as issue import (LANE-08, SEC-28)
- `parinn forge-reply send <post> <forge-discussion-item>` (P2): take a widening
  forge reply act from the person's principal surface after showing the exact
  post their own device seat wrote and the linked issue or review target; the B3
  bridge sends the post text to that review thread or linked issue using that
  person's own forge credential, and records the send status (LANE-08, LANE-36,
  SEC-28)
- `parinn fork choose <writer> <fork>`: choose which fork of an `equivocated`
  writer to keep (PEER-10); widening
- `parinn writer retire <writer>`: retire one of the principal's own writers
  (PEER-05); widening
- `parinn access-token mint|rotate|revoke`: mint or rotate an access token to
  enroll a device or peer, or to certify an ephemeral node's seats (PEER-06,
  PRV-10), widening, or revoke one, a cut unless it removes a pin from a restore
  block, which is widening (OWN-11)
- `parinn device-key rotate`, `parinn recovery-key write`,
  `parinn key-event-log confirm|choose|reject`,
  `parinn device|authenticator enroll|revoke`,
  `parinn service-account certify|revoke`, `parinn seat-key revoke`: rotate this
  device's device key with its recovery key, write a recovery key once,
  encrypted, to a new file, confirm an inception, choose which key event of a
  duplicity to keep, or reject an inception no confirm or `recovered` has
  counted, a node identity change event, or a void key event, a cut act (PRV-12,
  PRV-16, PRV-17, PRV-10), enroll or revoke a device, a paired phone included
  (OWN-17), or an authenticator (OWN-11), or certify a service account's
  principal key, its certificate marking whether the account relays text others
  wrote (PRV-10); widening.
  Revoke a service account's certificate (PRV-10) or a seat key (SEC-27); a cut
  unless it removes a pin from a restore block or, for a seat key, stops
  principal acts arriving, which is widening (OWN-11, SEC-27)
- `parinn ci-key enroll|revoke <room> <key>`: enroll a CI key to sign CI
  attestations, by the room's owner, recorded in the room (LANE-05), widening,
  or revoke one, a cut

A verb that takes a room act (`parinn room create`, `join`, `leave`, `kick`,
`bar`, `unbar`, `mute`, `unmute`, `post`, `link`, `present`, `pick` and `set`,
`parinn room-summary write`, by the facilitator's device seat (LANE-33), and
`request`, `parinn role request`, `parinn pin add`, `edit` and `unpin` of a
device-seat pin of a type that does not restore or written from a token-key-only
node, a verdict excepted, and `parinn list-removal make`) signs it with the seat
key of the principal's own seat in that room (LANE-23, LANE-24) and, but the
facilitator's program's (SEC-32), refuses unless its standard input and output
are a terminal (OWN-12). Create room, join, a join request and leave are checked
against admission and the add, every other room act against the seat's role
(LANE-24). The owner's device seat, but a paired phone's, has every room
capability, for room acts and the principal acts that need one, but writing a
room summary; its room acts edit and unpin only pins its principal wrote from a
device seat that do not restore unstamped, and make a list removal of any pin
but the intent or a verdict, while the owner's agents' run seats have only their
role and any appointment (LANE-16). Room acts carry none of OWN-11's classes: on
their own they never widen what reaches an agent, which only principal acts do,
and no pin, edit, unpin or list removal room act changes any restore block
(LANE-24, LANE-31, LANE-32).

Every other verb that records an act takes a principal act, signed at the
principal surface by its device's device key once PRV-10 ships, and recorded on
that device's device seat in the room it acts on, which the node first joins
without admission when its principal has a member seat there (OWN-02, LANE-31);
`import`, `rebuild`, `migrate`, `canary`, `doctor`,
`backup create`, `head-receipt make`, `result-receipt make`, `ui`, but
`ui --phone`, and `launch` record no principal act (but
`parinn ingest --path` to a path outside the
transcript roots records a widening principal act, OWN-11, OWN-12, REC-22,
SEC-18; `parinn ingest` without it records none), and `install` and `uninstall`
only the acts their entries name. One that acts on no room or on a room its
principal has no member seat in, or that a paired phone signs, goes to that
device seat in the personal room, naming the room, which shows it by address
(LANE-29). Each passes OWN-12 in its OWN-11 class, the same on every principal
surface. A verb marked widening also needs the controlling terminal and, where
required, a presence proof (OWN-11). No verb takes an expire act: a node records
it with its device key (LANE-25).

`held-request answer` is the verb for held requests, `verdict record` for
verdicts, and `witness-check start` for confirming a command taken from an
untrusted event (OWN-18), so one word never means two acts. Every command that
starts a B1–B3 component, but `parinn ui` and `parinn launch`, names that
component; SEC-01 applies however the components ship (OQ-32). Every address
argument accepts each form the domain model lists under
[Address](../domain-model/record.md), the ASCII input form included. Every
command MUST support `--json` output and MUST use documented exit codes (0
success, 1 failure, 2 usage error, 3 integrity failure).
