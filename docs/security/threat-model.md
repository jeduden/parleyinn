---
summary: >-
  ParleyInn's threat model by boundary register row: the threat sources
  acting across each of the register's rows, the controls that hold and
  whether M1 enforces them, the threats M1's own record adds, a
  control-by-control comparison with Zed Delta, and the review of each
  minor release (SEC-17).
---
# Threat model

This is the threat model SEC-17 asks for. It reads the
[boundary register](../srs/06b-boundary-register.md) row by row, names the
threat sources of [§6.1](../srs/06a-threat-model.md) that act across each row,
and points at the controls that hold. The assets, the threats T1 to T29 and the
residual risks stay in §6.1. A check reads this page against the register and
§6.1 (`the_threat_model_covers_the_register_and_compares_with_zed_delta`), so
a register row or a threat source added there fails it until it is covered
here.

Each row says how far its controls hold today. **Enforced in M1** names the
tests that prove it, and the check fails while one of them does not exist or
does not run. **Pending** names the milestone that builds the component, whose
controls are design until then. **Designed** marks a row that ships nothing to
enforce, such as a rejected one.

## Threat sources

| Id  | Threat source                                      | In scope                                                    |
| --- | -------------------------------------------------- | ----------------------------------------------------------- |
| S1  | Third party behind external content                | Yes, the primary threat                                     |
| S2  | Malicious or compromised MCP server                | Yes                                                         |
| S3  | Another principal on a shared host                 | Yes                                                         |
| S4  | Repository's commit authors                        | Yes                                                         |
| S5  | Supply-chain attacker                              | Yes                                                         |
| S6  | Process running as the same OS user                | For principal acts and a device seat's room acts only (T21) |
| S7  | Another principal with a seat, or an enrolled peer | Yes                                                         |
| S8  | Network attacker between peers                     | Yes                                                         |
| S9  | Web page in the person's own browser               | Yes                                                         |
| S10 | Root on the host, compromised Claude Code binary   | No                                                          |

## Across each boundary

- **B0, the core.** Opens no socket and starts no program but its kernel
  worker (tests:
  `the_core_executable_links_only_crates_its_reach_allows` and
  `the_core_opens_no_socket_and_starts_no_program_but_its_kernel_worker`).
  That evidence is static tripwires, clippy bans on `std::net` and
  `std::process` and a reach test over the crates the core links, plus a
  run-time sandbox that denies the network to every end-to-end test (ENG-12).
  It is not a proof: a build script, a procedural macro or a linked crate's
  own system calls lie outside the reach test.
  The sources that act across it carry bytes in through the harness's
  stdin and stdout, the transcripts and the files the core reads: S1 and S2
  (content), S3 (the home), S4 (repository files), S5 (the build) and S6.
  Controls: RCL-04's envelope and OWN-09's closed paths, SEC-01 and the reach
  evidence, SEC-05, SEC-08, SEC-16, SEC-18, I8's strict home.
- **S5, the build.** A supply-chain attacker acts through what the build
  pulls in and runs. Controls: every direct dependency rests on an accepted
  decision record (ENG-18, ENG-26), the lockfile is used as committed
  (`--locked`), `cargo deny` and `cargo audit` gate CI, the licence check
  covers every linked crate (ENG-30), and releases are signed and attested
  (ENG-20). Build scripts and procedural macros run at build time with the
  builder's reach; the reach test does not see them, so these controls, not
  the reach evidence, are what hold against them.
- **B1, machine.** Loopback or a same-user local endpoint only. S9 and S6 act
  across it; S3 reaches it only through the host. Controls: SEC-20's launch
  secret and Host and Origin checks, the acceptance that turns a component on,
  T21's residual risk.
- **B2, peer.** Encrypted, mutually authenticated connections to enrolled
  keys. S7 and S8 act across it. Controls: PEER-10, segments that carry their
  own signatures, I8's kept-as-theirs rule, SEC-22's switches.
- **B3, public.** Read-only publishing and outbound exchange with named hosts.
  S8 and S1 act across it. Controls: signed bundles, named hosts only, digests
  in receipts, nothing accepted from a notification host.
- **Outside.** What the harness, the principal's own tunnel or `git push`
  carry. ParleyInn adds nothing there (I4) and relies on S10 being out of
  scope.

## Register rows

| Row | Component or protocol                     | Boundary | Sources            | Controls that hold                                         | Status                                                                                                                                                                    |
| --- | ----------------------------------------- | -------- | ------------------ | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Hook handlers and the CLI                 | B0       | S1, S2, S3, S4, S6 | T1, T3, T9: SEC-05, SEC-16, SEC-18; I9 fail-open           | enforced in M1; tests: `@SEC-02`, `@SEC-05`, `@SEC-16`, `@SEC-18`, `@ENG-04` (I9 upon a panic) and `the_core_opens_no_socket_and_starts_no_program_but_its_kernel_worker` |
| 2   | MCP server                                | B0       | S1, S2, S6         | T1, T16, T29: SEC-06 envelope, RCL pull-only recall        | enforced in M1; tests: `@SEC-06` and `@RCL-01`                                                                                                                            |
| 3   | Kernel worker                             | B0       | S1                 | T8: bounds and deadlines (CMP-05, ENG-03)                  | pending, M4                                                                                                                                                               |
| 4   | CLI and TUI                               | B0       | S1, S3, S6         | T6, T16, T21: strict home, safe terminal text              | enforced in M1 for the CLI; tests: `@SEC-03` and `a_path_with_control_characters_is_shown_escaped`; the TUI is not built yet                                              |
| 5   | Harness strip                             | B0       | S1                 | T16: text printed, never added to the model's context      | pending, after M1: `parinn status --line` is not built yet                                                                                                                |
| 6   | Terminal notifications                    | B0       | S1                 | T16: terminal only, room petname, class and count          | pending, M5 (INJ-10)                                                                                                                                                      |
| 7   | Bundle export and import                  | B0       | S1, S4, S7         | T14, T17, T18: local files, attributed, untrusted (I8)     | pending, M9                                                                                                                                                               |
| 8   | Room-view component                       | B1       | S6, S9             | T15, T21: SEC-20 secret, loopback only, off until accepted | pending, M7                                                                                                                                                               |
| 9   | Desktop notifications and presence proofs | B1       | S6, S9             | T15, T21: raised by the loopback room view only            | pending, M7                                                                                                                                                               |
| 10  | Launcher                                  | B1       | S1, S6             | T20, T24: off until accepted, connects nowhere else        | pending, M7                                                                                                                                                               |
| 11  | Phone, before B2                          | B1       | S6, S8, S9         | T15, T22: the principal's own tunnel, phone-scoped secret  | pending, M7                                                                                                                                                               |
| 12  | Peer transport                            | B2       | S7, S8             | T17, T23, T26: mutual authentication, PEER-10, off         | pending, M8                                                                                                                                                               |
| 13  | Local discovery                           | B2       | S8                 | T17: random per-boot id and port only, never enrolls       | pending, M8                                                                                                                                                               |
| 14  | Access token for an ephemeral node        | B2       | S6, S8             | T22: secret from the environment, outbound only to named   | pending, M8                                                                                                                                                               |

| Row | Component or protocol                                   | Boundary | Sources    | Controls that hold                                                                          | Status                                                                                                                 |
| --- | ------------------------------------------------------- | -------- | ---------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| 15  | Presence and typing hints                               | B2       | S7, S8     | T14: signed, ephemeral, never stored                                                        | pending, M8                                                                                                            |
| 16  | Erasure, purge and quarantine requests                  | B2       | S7, S8     | T18: signed events, applied by this node's principal                                        | pending, M8                                                                                                            |
| 17  | Phone, over B2                                          | B2       | S7, S8     | T22: signed allow and deny events in its device seat                                        | pending, M8                                                                                                            |
| 18  | Publish component's listener                            | B3       | S1, S8     | T16: inbound, read-only, signed bundles                                                     | pending, M9                                                                                                            |
| 19  | Forge bridge                                            | B3       | S1, S7, S8 | T28: exact grants, replies only, no approval write-back                                     | pending, M9                                                                                                            |
| 20  | CI bridge                                               | B3       | S1, S8     | T19: attestations for an exact commit only                                                  | pending, M9                                                                                                            |
| 21  | Notification bridge                                     | B3       | S8         | T16: named hosts, petname, class and count, accepts nothing                                 | pending, M9                                                                                                            |
| 22  | Merging several seats' edits (rejected)                 | none     | S7         | Rejected for v1                                                                             | designed: rejected, nothing ships                                                                                      |
| 23  | The harness's own model traffic                         | outside  | S10        | I4: carries only what OWN-09's closed paths and recall write                                | enforced in M1 for recall; tests: `@SEC-06` and `the_core_opens_no_socket_and_starts_no_program_but_its_kernel_worker` |
| 24  | Harness started by the launcher                         | outside  | S6, S10    | The launcher adds no reach                                                                  | pending, M7                                                                                                            |
| 25  | Witness-check command                                   | B1       | S1, S4, S6 | T24, T19: fresh checkout, denied network and home                                           | pending, M7                                                                                                            |
| 26  | Blind peer storage                                      | B2       | S7, S8     | T17: stores ranges encrypted to the room's device keys                                      | pending, M8                                                                                                            |
| 27  | Commit hook                                             | B0       | S4, S6     | I7: installed only by explicit operation; no socket                                         | pending, M2 or M7 (ADM-13)                                                                                             |
| 28  | Room trailers and trailer links                         | outside  | S1         | Ids and a named host only, in the principal's own push                                      | pending, with the commit hook after M1                                                                                 |
| X1  | `parinn import https://…` (rejected)                    | none     | S1, S8     | A fetch from the core would break B0                                                        | enforced in M1; test: `the_core_opens_no_socket_and_starts_no_program_but_its_kernel_worker`                           |
| X2  | Phone view served over B2 (rejected)                    | none     | S7, S8     | B2 carries only what SEC-24 lists                                                           | designed: rejected, nothing ships                                                                                      |
| X3  | Terminal takeover across machines (rejected)            | none     | S6, S8     | Takeover stays on the harness's machine                                                     | designed: rejected, nothing ships                                                                                      |
| X4  | Web Push and vendor relays (rejected)                   | none     | S8         | A vendor's central service (CON-06)                                                         | designed: rejected, nothing ships (test: `only_the_core_is_built_and_it_sits_in_b0`)                                   |
| X5  | Update checks and telemetry (rejected)                  | none     | S5         | SEC-15: none is linked or written (test: `no_telemetry_crash_report_or_update_check_ships`) | enforced in M1; test: `no_telemetry_crash_report_or_update_check_ships`                                                |
| X6  | Forge approval and landing write-back (rejected)        | none     | S1, S7     | Replies only under LANE-08, LANE-36 and SEC-28                                              | designed: rejected, nothing ships                                                                                      |
| X7  | A ParleyInn rendezvous or relay host (rejected)         | none     | S5, S8     | No central service                                                                          | designed: rejected, nothing ships (test: `only_the_core_is_built_and_it_sits_in_b0`)                                   |
| X8  | A core process starting a B1 to B3 component (rejected) | none     | S1, S6     | The core never starts another component (SEC-01)                                            | enforced in M1; test: `the_core_opens_no_socket_and_starts_no_program_but_its_kernel_worker`                           |

## Threats M1's record adds

What the record of M1 holds and prints opens threats of its own. Each names
its sources, its control and how far that holds.

- **A transcript source cut, replaced or swapped after ingest** (S1, S6).
  `parinn verify` hashes each recorded source's bytes up to its ingest
  position again, once per run, and fails one cut below it or no longer
  beginning with what was ingested (ADM-09, REC-07). A source short of its end
  passes only while a running MCP server holds it, or for 10 minutes after an
  ingest left its ingest marker there. Enforced in M1 (tests:
  `a_transcript_source_cut_or_rewritten_after_ingest_fails_verify` and
  `a_source_an_ingest_left_short_fails_verify_once_its_marker_is_old`).
  Completeness covers only the sources the record names: a transcript it
  never recorded is not looked for.
- **A forged served marker** (S6). Verify takes a transcript as served while
  a lock is held on an MCP server's start marker that names it. Any process of
  the same OS user can take such a lock and name any transcript, and a short
  source then passes: the marker is not tied to a process that is an MCP
  server of this home. A residual risk under T21, as S6 is out of scope here.
- **An unsigned record cut or rewritten** (S6). Until signed segment seals
  (REC-18), the record's integrity is `unsigned`: a writer's log cut at its
  tail, or the store rewritten with every chain whole again, verifies, and
  `parinn verify` says so in its own line. Pending, M7.
- **Erasure residue** (S3, S6). A purge erases each event's content,
  commitment key, preview, payload and transcript timestamp, and each prompt
  commitment with its key, takes its search index postings out and vacuums
  both files with secure delete (ADM-07, SEC-14). It recomputes the
  consumed-prefix hash of each transcript source with a purged line, each
  purged or refused line's bytes zeroed, so the hash confirms no guess of
  them (SEC-31). A purge that cannot read the transcript leaves a hash that
  confirms nothing and counts the source (I6). What stays is each such
  line's position, its length and the harness's own `uuid`, as REC-04 keeps
  it. Another source that holds the line as a repeated line, or a later
  transcript generation that skipped it, keeps its hash over the line's
  bytes, open as OQ-57. The audit's purge entry names the
  range and the act, never the content. The store's tests pin what is left
  (`crates/store/src/source/purged/tests.rs`).
- **A copy a purge does not find** (S3). A purge takes the two kinds of copy
  SEC-31 names in the record: the recall results that name what it erases, by
  address, and its line recorded again, by harness `uuid` within the transcript
  directory and by content. An event under that `uuid` with other content is its
  own and stays, unnamed. Any other line that names a purged event in an
  envelope may hold a copy: `parinn event` run in a shell, a tool result whose
  call ingest did not read, a line cut short. Such a line stays, is audited and
  counted, and is named to purge by its own range (I6). No address reaches a
  copy without its envelope, the same line in another transcript directory or
  without a `uuid`, nor the harness's own lines that copy a prompt's text
  (`last-prompt`, `queue-operation`, `api-request-blob`): purge those by
  their own ranges. Open, M3 phase 3.
- **A purge or a refusal used against the record** (S1, S2, S4). Hostile content
  that knows a purged address can forge an envelope naming it, to have its own
  line, and what else that line holds, purged as a copy or refused. Only a line
  whose tool results are envelopes ParleyInn's own MCP server returned, and
  nothing else, is a recall result (SEC-31). An envelope inside a text it
  recalls is that text's, and one the harness writes beside it, as the name of a
  folder or a branch, is not the server's. So a page, a file, another tool's
  output and a prompt that name one all stay (I1). Tests:
  `only_what_parleyinn_s_own_server_returned_is_a_recall_result`,
  `an_envelope_inside_a_recalled_text_makes_no_recall_result_of_what_it_names`
  and `what_stands_beside_a_recall_result_in_its_line_changes_nothing`.
  The class goes by the name the harness gives the server, `parinn` or, from
  ParleyInn's plugin, `plugin_parinn_parinn`. A name that only begins so, such
  as `parinn__docs`, is another server's (test:
  `a_server_whose_name_only_begins_like_parleyinn_s_own_is_not_taken_for_it`). A
  repository whose own MCP server the person approves under one of the two names
  can have the lines of that server's results refused or purged, and no other.
  Each is audited and counted, and the harness's transcript still holds it.
- **A secret stored before redaction** (S1). Ingest redacts each line before
  anything is written (SEC-08). Enforced in M1 in part (test:
  `ingest_redacts_before_anything_is_written`); the SEC-08 scenario is still
  pending.
- **Verify, status or doctor output as an injection path** (S1). Their output
  goes to the terminal, never into the model's context through I2's paths,
  and every transcript path they print has its control and format characters
  escaped (T16). Enforced in M1 for transcript paths (test:
  `a_path_with_control_characters_is_shown_escaped`). An agent that runs such
  a command itself reads its output as tool output, outside OWN-09's closed
  paths.

## Comparison with Zed Delta

Zed Delta is the one shipping system that keeps an agent's conversation and
its edits as one replicated record. The research notes in
`research/notes/git-alternatives-for-agent-sessions` hold what it publishes.
That is blog text. Where it says nothing about a control, the cell says so.

| Control                    | ParleyInn                                                                                                                                                                                                  | Zed Delta                                                                                       |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Record signing             | Each writer's log is a hash chain; the device key signs seat certificates and key events (PRV-11, PRV-12). Signed segment seals come with REC-18                                                           | Not documented publicly; conversations are replicated by Zed's service                          |
| Trust in other principals  | Another principal's content is attributed to its seat key and untrusted, except where I2 trusts it, such as under this principal's own stamp or trust grant (I2, I8)                                       | Not documented publicly; teammates' conversations are replayed to agents as first-class content |
| Central-service dependence | None: no central or third-party service, no telemetry (I4, SEC-15, CON-06; test: `no_telemetry_crash_report_or_update_check_ships`); every component runs on the principal's own nodes                     | Conversations live in DeltaDB, Zed's service with local replicas                                |
| Key custody                | Keys stay in the node's OS key store or owner-only files, not the store (SEC-10; tests: `no_key_reaches_the_store`, `a_saved_key_loads_back_from_a_file_only_its_owner_reads`). Logs and exports: unproven | Not documented publicly                                                                         |

## Review record

Every minor release is reviewed against the register and §6.1 before it ships,
and the release checklist names this page. A row is added in the change that
reviews the release. A release is reviewed only by someone other than who
wrote its threat model, which the check refuses otherwise. An outcome still
awaiting a reviewer passes the check, so a change can land; the release gate
is what must refuse to ship it.

| Release | Written by                    | Reviewed by | Outcome                                                            |
| ------- | ----------------------------- | ----------- | ------------------------------------------------------------------ |
| 0.0     | the agent that wrote phase 15 | no one yet  | Written against the register of M1; awaiting the security reviewer |
