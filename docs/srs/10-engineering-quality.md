---
title: "10. Engineering quality (ENG)"
summary: >-
  Engineering quality requirements (ENG): code organisation, testing,
  static analysis, supply chain, and process. Those of the review
  continue in 10a.
---
# 10. Engineering quality (ENG)

ParleyInn is security-critical infrastructure written from scratch. These
requirements define the quality bar for the codebase and the delivery pipeline.

## 10.1 Code

### ENG-01

- Pri: P0
- Ver: I

Every toolchain the repository builds with MUST be fixed to an exact version in
the repository: a `rust-toolchain.toml` naming an exact Rust release for the
product, an exact dated nightly for the jobs that need one (`cargo-fuzz`, Miri,
ThreadSanitizer), exact Node.js and package-manager versions for the browser
room view client's build.
Release builds MUST strip build paths (`--remap-path-prefix`), embed VCS
information, and link no dynamic library beyond the operating system's; the core
executable links none at all on Linux (CON-02).

### ENG-02

- Pri: P0
- Ver: I, T

Product code MUST be organised as a Cargo workspace: one binary crate per
executable and library crates with one responsibility each (e.g.
`adapter-claudecode`, `ingest`, `provenance`, `redaction`, `flag`, `store`,
`payload`, `search`, `recall`, `envelope`, `landmark`, `pin`, `restore_block`,
`kernel`, `audit`, `configuration`, `administration`, `mcp`, `hook`), and the
browser room view client as one TypeScript package that depends on nothing of
the core but its generated types.
Allowed dependency directions MUST be declared and enforced by a CI check.

### ENG-03

- Pri: P0
- Ver: I, T

Crates MUST NOT keep mutable global state (no `static mut`, no global cell or
lock containing mutable state).
All I/O MUST go through traits injectable in tests.
Every blocking operation MUST take a deadline, carried directly or by a
cancellation signal that a deadline fires.
Code computing derived artifacts MUST read no wall clock or randomness (I10).

### ENG-04

- Pri: P0
- Ver: I, T

Errors MUST keep their cause chain (each error type exposes its cause); each
failure class that feeds a counter (OPS-01) MUST have a typed error.
Panics MUST NOT cross crate boundaries; release builds MUST unwind on panic, and
the hook handler and MCP entry points MUST catch it (`catch_unwind`), fail open,
and audit; a hook handler MUST suppress the default panic message (§9.1).

### ENG-05

- Pri: P0
- Ver: T

Logging MUST use `tracing` with structured fields, and log fields MUST pass
through redaction.

## 10.2 Testing

### ENG-06

- Pri: P0
- Ver: T

A crash-consistency test MUST kill ParleyInn processes at randomized points
during ingestion, purge, migration, and rebuild — at least 10,000 iterations per
nightly job — and verify all invariants after each.

### ENG-07

- Pri: P0
- Ver: T

Coverage-guided fuzzing (`cargo-fuzz`) MUST cover the transcript parser, hook
input decoder, `event_search` query parser, envelope encoder, field sanitizer,
redactor, and configuration parser, running continuously in nightly CI with the
corpus committed.
Any fuzz crash is a release blocker.

### ENG-08

- Pri: P0
- Ver: T

Property-based tests MUST cover: within each writer's log, `seq` strictly
increasing and gap-free, so that no two events share an address (writer, `seq`);
ingest-twice equals ingest-once; every order in which a rebuild reads the same
key events derives the same key event logs, and adding key events no committed
recovery key signed, or confirms, chooses or rejects without a presence proof or
a key counting independently, never adds a `witnessed` writer (PRV-12, PRV-16);
where a `SessionStart` hook observation marks a harness fork, every order of
ingesting its transcripts within the hold window, on an injected clock, records
each repeated line in the same writer with the same repeat references (REC-04);
after any sequence of appends and §8.5 lifecycle events, each derived artifact's
canonical digest as kept equals that of a rebuild from nothing; envelope
encoding round-trips any byte sequence; sanitized fields never contain restore
delimiters.

### ENG-09

- Pri: P0
- Ver: T

Data races MUST be excluded: safe Rust rejects them at compile time, and every
`unsafe` block that shares memory between threads MUST run under Miri or
ThreadSanitizer in CI.
A nightly soak test MUST run 50 concurrent writers to 1M events and verify
invariants, among them that no two events share an address (writer, `seq`) and
no `seq` is duplicated or skipped within a writer's log.
Every pull request MUST run the same checks at a smaller N, 50 writers and
10,000 events in all; the nightly run's result is the evidence for the 1M claim.

### ENG-10

- Pri: P0
- Ver: T

Golden-file tests MUST compare the exact bytes of restore blocks and envelopes
for fixture records with committed files (INJ-06).

### ENG-11

- Pri: P0
- Ver: A

Line coverage MUST be ≥ 90% for security-sensitive crates (`provenance`,
`redaction`, `flag`, `search`, `envelope`, `restore_block`, `pin`, `landmark`,
`configuration`) and ≥ 80% overall.

### ENG-12

- Pri: P0
- Ver: T

The end-to-end suite MUST run each component's entry point confined to its
boundary: all network denied for the core (the hook handlers and the CLI, each
harness adapter's transcript and hook part among them, the MCP server, the
kernel worker and the TUI); all but loopback denied for the room-view component
and the launcher; each of the peer, publish and bridge components confined to
its register rows.
It MUST fail on any socket outside the boundary the register assigns (SEC-19).

### ENG-13

- Pri: P1
- Ver: A

Mutation testing SHOULD run on security-sensitive crates and score at least 70%.

### ENG-14

- Pri: P0
- Ver: T, I

Tests MUST run with isolated `HOME` and `PARINN_HOME`; a guard MUST abort any
test that touches the real `HOME`, a real ParleyInn home or real Claude Code
configuration.
The repository MUST NOT contain agent instruction files that direct agents to
run destructive commands against non-isolated state.

### ENG-15

- Pri: P0
- Ver: T

A benchmark suite MUST cover NFR-01..05, with a CI gate failing on a
statistically significant regression greater than 10%.

## 10.3 Static analysis and supply chain

### ENG-16

- Pri: P0
- Ver: T

CI MUST gate on `cargo clippy` with warnings denied, `cargo fmt --check`,
`cargo-deny` (licenses, bans, sources), `cargo-audit` (no known vulnerabilities
in the dependency tree), the TypeScript compiler in strict mode and a linter for
the browser room view client, and custom checks.
Every crate that parses content from outside the trusted sources or decides
trust MUST carry `#![forbid(unsafe_code)]`.
A build-time check MUST fail when code that computes derived artifacts reads a
clock or randomness (I10), or when restore content is built from anything but
trusted text (SEC-07, I2).
Build-time evidence MUST show, per component, what network and program-start
reach the code it can execute has, dependencies and code that runs as the
process starts included: no network for the core, and no program start except
its own kernel worker; program start only in the launcher; listening only in the
room-view component (loopback only), the launcher (loopback, or a local endpoint
only the same OS user can reach), the peer component and the publish component;
off-machine connections only in the peer, publish and bridge components.
CI MUST fail when that evidence is missing or shows more reach than the register
(§6.3) grants, whatever the packaging.
A check of the list CI gates on MAY be answered by a result receipt only where
`parinn result-receipt check` accepted it (ENG-44) and the default branch says
that a result receipt may answer that check on the changed paths; every other
check, and every check on a path `CODEOWNERS` names, MUST run on the forge's CI,
where only an earlier pass of the forge's CI that ENG-49 lets it reuse answers a
check without running it.

### ENG-17

- Pri: P0
- Ver: T

Contract tests MUST replay recorded hook inputs and transcripts for every
supported Claude Code version (NFR-11).
An assumption's scenario MUST check it on each supported version that records
its flow, and at least one supported version MUST record it.
A nightly live end-to-end test MUST drive real Claude Code headlessly through
compaction, restore, and recall.
The nightly job MUST also record a transcript and hook inputs from the newest
Claude Code release and fail on any format drift (REC-26).
Recorded fixtures MUST pass a check for residual identifiers, such as an
account's email address, organization id, home paths and the names of its skills
and connectors, before they are committed or any recording is logged or kept as
a CI artifact, with its drift case (ENG-27).

### ENG-18

- Pri: P0
- Ver: I

Every direct dependency MUST be justified by an accepted ADR (ENG-26) that
states its purpose, license, maintenance status and the alternatives considered,
and `DEPENDENCIES.md` MUST list those ADRs.
Licenses MUST be on an allow-list (Apache-2.0, MIT, BSD, ISC).
The target is ≤ 13 direct dependencies linked into a shipped executable; a
dependency only tests, fuzz targets or the repository tooling use still needs
its ADR and an allowed license, but does not count toward it.
[ADR-2612221801](../adr/ADR-2612221801-thirteen-shipped-dependencies.md)
records the target.
Updates MUST go through reviewed pull requests.

### ENG-20

- Pri: P0
- Ver: T

Release artifacts MUST be signed with Sigstore (keyless), carry SLSA Build Level
3 provenance and an SPDX SBOM, and be published with a signed checksum file.

### ENG-30

- Pri: P0
- Ver: T

Every crate linked into a shipped executable, other than the workspace's own,
MUST carry a license text in its published source, and the repository MUST keep
no license text for a crate that ships none: such a crate is removed or
replaced.
A crate is linked when a normal-dependency path from a binary under `crates/`
reaches it with `cargo metadata --filter-platform <target-triple>` for any
release target the build workflow names (ENG-31); build-only, proc-macro, test,
fuzz and tooling crates are not.
A pull request that adds or updates a dependency MUST fail CI when any crate it
links in has no license file, or when a license file's text does not match the
canonical text of a license in the crate's declared SPDX expression (a tool in
the repository keeps the canonical text of every license on the allow-list in
`deny.toml` and of every license a `deny.toml` exception grants, with a
placeholder for the holder, year and name a template fills in, and for
Apache-2.0 an optional appendix; a file matches when, ignoring case, whitespace
and copyright lines, it fits that text), so a new dependency is caught in the
pull request that adds it; the CI step runs the repository's `license-check`
with `--locked`.
The check MUST read only `Cargo.lock`, `cargo metadata` and the sources `cargo`
has already fetched, and MUST add no dependency to a shipped executable.

### ENG-31

- Pri: P0
- Ver: T

The core executable (`parinn`) MUST embed, and print with `parinn licenses`, the
committed `THIRD_PARTY_LICENSES` file of its own release target, kept at
`licenses/<target-triple>/THIRD_PARTY_LICENSES`: the name, version, license and
full license text and copyright lines of every crate linked into the core for
that target, and of any other third-party code compiled into it (SQLite,
compiled in; the Rust standard library, which `cargo metadata` does not list; on
the musl targets, the C library; and, on a target that links another runtime
statically, that runtime).
The release targets are the closed list the build workflow names, and a target's
build selects its own file.
A crate is linked for a target when a normal-dependency path from a binary under
`crates/` reaches it with `cargo metadata --filter-platform <target-triple>`;
build-only, proc-macro, test, fuzz and tooling crates are not.
A tool in the repository MUST generate each file from `Cargo.lock`,
`cargo metadata` and a fixed list in the tool of the code that is compiled in
without being a crate (SQLite, the Rust standard library, the musl C library and
any other runtime a target links statically), deterministically: the same
lockfile yields the same bytes, in a sorted order, with no timestamp, host path
or randomness.
CI MUST regenerate every target's file and fail a pull request when a committed
file differs, so the change that adds a dependency also regenerates them.
A test per target MUST prove the build embeds that target's own file, by
comparing the embedded text with that target's committed file and by the
committed files of any two targets whose linked crates differ differing in
bytes, so that comparison tells a wrong selection between them (targets that
link the same crates, such as the two musl targets, carry identical files), so a
wrong target selection cannot ship silently.
The release build MUST fail when a built executable's `parinn licenses` output
differs from its target's regenerated file.
The text reaches the node's principal inside the executable, which ENG-20 signs
and attests.
Any other executable a component ships in (OQ-32) MUST carry the same for the
crates linked into it.
Embedding it MUST add no dependency and no network access to the core (ENG-18,
SEC-01).

### ENG-33

- Pri: P0
- Ver: T

Every workflow under `.github/workflows` and composite action under
`.github/actions` MUST pin each action and reusable workflow it uses from
outside the repository to a full 40-character commit sha, with the version that
sha carries in a comment after it, and a container image it names with
`docker://` to its sha256 digest; only the repository's own actions and
workflows (`./`) go unpinned, so a moved tag or branch cannot change what CI
runs (T11).
A `run:` script MUST NOT expand with `${{ }}` a value a pull-request author can
set: any `github.event` field (a pull request's title or body, a branch name, a
comment's body), `github.head_ref`, or an `inputs` value; such a value MUST
reach the script through the step's `env:`, read there as a quoted shell
variable, so the shell never parses it as code.
A check in the repository MUST fail CI when any workflow or composite action
breaks either rule, and CI MUST also run zizmor over `.github`, so the pull
request that adds an unpinned action or an untrusted expansion fails.

### ENG-42

- Pri: P1
- Ver: T

`parinn result-receipt plan` MUST work out, from the default branch's list of
checks and a commit, which checks a result receipt for that commit needs, and
MUST start none of them.
The list of checks MUST hold one check entry to a line, its check's name and its
command, and a check entry's entry digest MUST be the SHA-256 of that line's
bytes without its line feed, so a changed command is another check entry; `plan`
and `make` read the list at the path `--checks` names, which each planned command
carries (§9.5).
Each check MUST run as its own tool call of the editing run, so its result is an
own check (LANE-05); a check script each repository copies and owns MAY start them,
one per tool call, until the launcher takes the start over under an accepted
ENG-29 decision record.
A check entry MUST be able to declare that its check's answer turns on no
service, local or remote, and on no clock or chance, so its entry digest covers
the declaration; only such a check's pass MAY be reused (ENG-48).
`plan` MUST name apart, and `make` MUST sign as reused, a check a reused pass
answers (ENG-48).
`parinn result-receipt make` MUST then sign a result receipt holding the commit
and its tree, every own-check result its node recorded for that commit, each
bound by digest to its check entry in the default branch's list of checks and keeping
its evidence class, at most `own check`, the review outcome as the review wrote
it (ENG-28), the digests of the list of checks and the reviewer definitions it
ran under, the digest of the earlier result receipt it names, and the SHA-256
digest of the `parinn` release executable that signs it, which that executable
reads of itself.
`make` MUST first run the ingest `parinn ingest --all` runs, itself and starting
no program, then compare the record as one snapshot holds it; while a transcript
fails to ingest or a hook observation waits outside the record, every result
MUST be `unbound`.
A result whose tree is `unbound` MUST be signed as `claim`, and `make` MUST name
its check with why, never its command, which `parinn result-receipt plan` gives,
for the check to be run again, and count and audit it (I6).
`make` MUST sign every commit it is asked for, pass or fail, and MUST sign each
result and the review outcome exactly as recorded, so a receipt never raises a
result's evidence class and always shows which results were reused and which
ran fresh (§1.2).
The signed bytes MUST open with a fixed domain tag that no principal act, post,
pin or other receipt carries, and MUST be signed by the node's device key or, on
an ephemeral node, by the token key its access token carries, with its token
certificate in the receipt (SEC-10).
The default branch MUST list the device keys that may sign result receipts, never
one key per node, in the device key list under `.github/`, a path whose changes
its code owner approves (ENG-21), one key to a line with its public keys (PRV-19).
Neither command MAY open a socket or start a program (I4, ENG-16).

### ENG-43

- Pri: P1
- Ver: T

Each `parinn` release MUST ship a GitHub action, a way the CLI ships to a forge
(OQ-32), that runs `parinn result-receipt check` (ENG-44) and is a stable
interface other projects rely on: its inputs, outputs and exit statuses MUST be
documented, and a change to any of them MUST follow semantic versioning and
ENG-23's deprecation rule.
The action MUST run nothing the pull request supplies: it MUST take the `parinn`
executable, the list of checks, the device key list and what each of its keys may
answer from the default branch, never from the pull request's tree, and MUST
refuse an executable whose digest is not one the default branch locks or whose Sigstore
identity is not the release workflow's (ENG-20).
It MUST hold no model credential and no permission to write, and MUST report its
decision without posting a forge approval: the workflow that uses it decides
what to post.
Its release MUST be signed, with provenance, like the `parinn` executable's
(ENG-20).

### ENG-44

- Pri: P1
- Ver: T

`parinn result-receipt check` MUST check a result receipt with no network, no
agent and no model credential, and no model MAY read the receipt.
It MUST accept a result receipt only when it parses under a strict schema within
its size caps, opens with the result receipt's domain tag, verifies under a
device key the default branch lists, directly or through a token certificate
that key signed (ENG-42), and none of the receipt, that certificate and that
key's line of the device key list is Ed25519-only (PRV-19).
It MUST also hold that the executable digest the receipt names is one the
default branch locks, that its list of checks and reviewer definitions are the
default branch's, that its commit is the head under check and its tree that
commit's tree, and that each result's entry digest matches the default branch's
list of checks.
For each reused pass the receipt carries under the default branch's check entry,
it MUST hold that the input list matches the digest signed, that the entry
declares what ENG-42 asks for reuse, and that every fact of the list about the
repository's files holds on the receipt's tree; a reused pass that fails one of
these is a refusal.
The facts of an input list about anything outside that tree are the signer's word,
like the result itself.
A check the default branch requires for the change that the receipt answers
with no passing own check, or answers under another entry, MUST count as a gap
for the forge's CI to run, never as a pass or a failure.
The review outcome a receipt carries MUST pass the default branch's decision
code again over the reports beside it (ENG-28), and MUST count as the
pull-request author's own word, never as a reviewer other than its author,
until the stakeholder decides otherwise under ENG-21.
It MUST refuse a receipt when an earlier result receipt it names is missing,
and one that gives another answer for an input an earlier receipt answered.
Each refusal and each gap MUST be counted and named with its reason (I6).

### ENG-48

- Pri: P1
- Ver: T

A check's earlier pass MAY answer it for a tree it did not run on, as a reused
pass, only when every fact of its input list holds: its command, the programs it
started, the environment it was given and what it found in the files.
A check MUST NOT be reused unless its check entry on the default branch declares
what ENG-42 asks for reuse.
The watch program MUST be one the repository owns, apart from the
core, which starts no program and only reads its file-access report (I4, ENG-16).
The report MUST hold each file the check's processes opened, outside the
repository included; each name they looked up or probed with its absence, kind,
mode, link target and, where no digest tells it, file size; each folder listed
with its names; and each program they started with its interpreter and loader.
A pass MUST NOT be stored for reuse when the check failed, timed out, was killed,
needed a retry or was a test check that ran no test; when an input changed while
it ran; when it was handed a file already open; when it left a process behind;
when it read another checkout or shared a build folder with one; or when its
tracking cannot be shown complete.
A check whose input list differs only in the contents of files MUST run first as
a restricted check of that list: a pass stores it, and a failure, which is no
retry and no answer, MUST run the check again watched in the same tool call,
whose outcome is the check's.
A restricted check MUST read or start no file but those of its input list, build
folder and own temporary folder, beside `/proc`, `/sys` and `/dev` devices that
hold no file, and MUST NOT store a pass when that build folder holds a build at
its start.
Where a name or a listed folder differs, the check MUST run watched.
A new input list counts only after a restricted check of it passes.
The check's tool result MUST hold its input list's digest, so the record does.
Passes MUST be kept by the contents of the files they rest on.
A check MUST be answered through at most eight input lists that differ in what
they name, the eight used last.
A check that gave a pass and a failure for the same facts MUST NOT be reused
again under that check entry.
For a check a reused pass answers on a node, `plan` MUST compare the facts of
its input list itself, starting nothing, and name it apart from those to run.
`make` MUST sign that earlier own check's result, as the record holds it, with
its run, the tree it ran on, its input list and that list's digest; a list whose
digest that own check's tool result does not hold MUST answer nothing.
A reused pass MUST be marked as reused wherever it is shown, naming the run or CI
run it came from, and MUST never raise an evidence class (§1.2).
Each pass not stored, each reuse refused and each stop MUST be counted and named
with its reason by the program that decides it (I6).

### ENG-49

- Pri: P1
- Ver: T

On the forge's CI, a pull request MAY reuse only a pass of a CI run on the
default branch or of that pull request (ENG-48), and a CI run on the default
branch MUST run every check.
CI MUST take the watch program, and the code that keeps and reuses passes, from
the default branch, never from the pull request's tree.
Neither the code under check, nor a workflow that runs a pull request's code with
the default branch's rights, MAY write where passes are kept.
CI MUST NOT reuse a pass on a change to a path `CODEOWNERS` names.
Of the passes a CI run would reuse, it MUST run at least one in ten, rounded up,
all the same.
A check that fails when so run, or on the default branch for facts a reused pass
answered, MUST open a forge issue, and CI MUST reuse no pass until the default
branch passes it again and that issue is closed.
Each such stop MUST be counted and named with its reason (I6).

## 10.4 Process

### ENG-21

- Pri: P0
- Ver: I

All changes MUST land through reviewed pull requests with signed commits and no
direct pushes to the main branch.
Every pull request MUST be approved by a reviewer other than its author, and
that reviewer MAY be an AI agent.
Only a change to what guides the review MUST also be approved by the stakeholder
`CODEOWNERS` names: the agent instructions (`CLAUDE.md`, `AGENTS.md`, `.claude/`
and `docs/agents/`), the review's code, cases and scorecard (the
`tooling/review-*` crates), CI and the merge rules (`.github/`, with
`CODEOWNERS` itself, and `scripts/`), the manifests and tool pins CI builds and
checks with (the `Cargo.toml` of the workspace, of each of its crates and of the
fuzz crate, the mise files and each `rust-toolchain.toml`), the bans and
acceptances CI holds the code to (every `clippy.toml`, `deny.toml`,
`codecov.yml`, the accepted benchmark regressions and the recall evaluation's
baseline) and the linter configuration (`.mdsmith.yml`). `CODEOWNERS` MUST name
a code owner on no other path, so every other change, to the specification, the
decision records, the scenarios or Rust source outside the review's crates,
lands on a reviewer's approval alone and waits for no act of the stakeholder but
the consent ENG-34 asks for and the approval ENG-29 asks for.
The stakeholder's consent to a change MUST be a pull-request comment whose whole
text is `/consent`, written by a code owner, posted through no app and never
edited; a review's text MUST NOT consent.
It MUST consent only to the diffs the reviewer app's last review before it
listed, each file's by a diff digest over its whole diff section, context
included, hunk places and a text file's blob names excepted, so a merge of main
that leaves the file's hunks as they were keeps the consent and any other change
to them voids it.
A review finding that waits on consent MUST list every file that waits.
Main's protection MUST also require on every pull request the review gate's
check (ENG-28), taken from the reviewer GitHub App alone, so no other reviewer's
approval stands in for the agent's.
The review MUST read the head as git merges it into main, as landing it would
leave main.
It MUST NOT run on a head that git cannot merge with main, and MUST name the
files that conflict.
AI-generated changes MUST be labelled.

### ENG-22

- Pri: P0
- Ver: I

Every privacy or data-flow statement in the documentation MUST reference the
test that proves it.
A statement MUST cite it after `test:` or `tests:` by the test function's name
or a non-pending scenario's `@ID`, and a check MUST resolve each citation to a
test that exists and is not ignored.

### ENG-23

- Pri: P0
- Ver: T, I

Releases MUST follow semantic versioning and ship a changelog and upgrade notes.
Backward compatibility starts at 1.0.0: from 1.0.0 on, each release MUST test
migrations from every earlier minor release at or after 1.0.0, and a deprecation
MUST last at least one minor release.
Before 1.0.0 a release MAY change a segment format, store schema, CLI command,
MCP tool, settings key, event or the GitHub action's interface (ENG-43) in
place, with no migration, old-format reader or deprecation, and its upgrade
notes MUST name each such change; when it raises a segment's format version or
the store's schema version, they MUST also say that a segment or store at the
earlier version is refused (ADM-05).

### ENG-24

- Pri: P0
- Ver: I

The repository MUST contain `SECURITY.md` with a private disclosure channel and
a 90-day coordinated disclosure policy.
Security fixes MUST be backported to the latest minor release.

### ENG-25

- Pri: P1
- Ver: I

The project SHOULD have at least two active maintainers and an incident-response
runbook before v1.0 general availability.

### ENG-26

- Pri: P0
- Ver: T

Every design decision MUST be recorded in one ADR file under `docs/adr/`, named
for its unique id, with a title, a status (proposed, accepted or superseded) and
a one-line summary.
A decision that changes MUST be recorded as a new ADR, and the ADR it replaces
MUST be marked superseded and name the ADR that supersedes it.

### ENG-27

- Pri: P0
- Ver: T

Every check that keeps the specification, its scenarios and the repository's
records in step MUST have a registered drift case.
CI MUST inject every drift into a copy of the repository on each push to main
and, on a pull request, at least every drift for which the change touches the
file the drift edits, its check's own test, step, scenario or script file, or the
case file that registers it, and MUST fail when the check does not catch one it
injects.

### ENG-29

- Pri: P0
- Ver: I

A change to an invariant, to a requirement marked for I2 review (PRV-10, PRV-11,
PRV-12, PRV-13), to one I2 or I4's boundaries rest on (PRV-08, INJ-01, INJ-02,
INJ-04, INJ-10, OWN-04, OWN-07, OWN-08, OWN-09, OWN-10, OWN-23, OWN-24, OWN-26,
OWN-29, OWN-30, LMK-03, RCL-04, SEC-01, SEC-06, VIEW-15), one those defer to
(INJ-03, LANE-30, OWN-03, SEC-19, SEC-26, SEC-28) or split from them (PRV-15,
PRV-16, PRV-17, PRV-18, PRV-19), to the default trust policy or limit (PRV-02,
PRV-04, PRV-05), or to this one, MUST land only with an accepted ADR recording a
named human security reviewer's approval, and with the stakeholder's consent
(ENG-21) to the diff of each file holding the change; any other comment MUST NOT
count.
No B1, B2 or B3 component MAY go past a prototype before that ADR is accepted.
Prototype code MUST be provably absent from release artifacts and from every
tagged release.
[ADR-2612220801](../adr/ADR-2612220801-reject-ed25519-only-objects.md)
records PRV-19's place in this list.

### ENG-34

- Pri: P0
- Ver: T

The review bundle (ENG-28) MUST raise a finding, with no agent, for every
source, test, feature or configuration file a pull request adds or changes that
holds more lines than its kind's limit, outside the data under `testdata/`,
`fuzz/corpus/`, `research/` and `plan/`: 1000 for Rust (`.rs`, a module's
`tests.rs` among them), 500 for Gherkin (`.feature`), 500 for YAML (`.yml`,
`.yaml`), 200 for TOML (`.toml`) and 200 for shell (`.sh`); Markdown is held to
its own caps by `mdsmith check .`, and JSON, mostly data, has no limit.
It MUST also raise a finding for every changed file no review specialist reads,
by its type or its path, so that only a generalist does, lock files and
generated files (`Cargo.lock`, `target/`, `*.lcov`) aside; this requirement
restricts the review to no kind of file.
Each finding MUST be on the file as a whole and take the finding form with the
path alone in place of `path:line`:
`path — if not addressed: <consequence> — ENG-34` for a file past its limit,
whose consequence is that a file past the limit exceeds what a reviewer reads
whole and what maintainers can hold in view, with its lines and its limit; and
`path — if not addressed: <path> reached the merge unread — ENG-28` for a file
no specialist reads.
Both MUST be nits, listed in the review bundle and the deterministic findings
with the others: the generalists weigh them, and only this requirement sets a
limit.
The finding stays a nit, and CI MUST also fail, apart from the review, on a file
of the repository past its kind's limit, under the same exclusions, that the
size list (`tooling/engineering/oversize.txt`) does not list, and on a listed
file whose lines are not exactly those listed, naming the file, its lines and
its listed lines: a file that grew MUST be split, and a file that shrank yet
stays past its limit MUST have its listed lines lowered, so a regrowth cannot
hide behind an old number; a listed file that fits its limit, or is gone, MUST
leave the size list, so the size list only shrinks.
The review bundle MUST also raise a blocking finding, with no agent, for a
change that adds a file to the size list or raises a file's listed lines, until
the stakeholder consents (ENG-21) to the size list's diff; a change that
only lowers or removes listed lines raises none and waits for no act of the
stakeholder.
The CI check reads the working tree, so it also leaves out what no pull request
adds: git's store, `.tmp/`, other checkouts under `.claude/worktrees/` and
`fuzz/target/`, cargo-fuzz's build output, which `fuzz/.gitignore` keeps out.

### ENG-35

- Pri: P0
- Ver: T

The specification, scenarios, documentation outside research notes and
historical records, agent instructions and each name of a function, type,
module, crate, CLI verb, MCP tool, settings key or event MUST name what is
ParleyInn's own only in the domain model's concepts (`docs/domain-model`),
beside the words its hub leaves to an outside domain or engineering tooling, and
MUST use a term the model excludes only where its hub allows.
The specialists of the specification's sections, the model's concept files and
its hub (ENG-28) MUST report each breach as a finding linked to it.
