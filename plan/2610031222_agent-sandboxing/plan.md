---
id: 2610031222
title: "Sandboxed agents: the boundary ParleyInn's owner acts rest on"
status: "🔳"
summary: >-
  Eight residual risks (R1 to R8, §6.1) remain while an agent runs
  unsandboxed as the user's own OS user: it can type into the harness,
  replace ParleyInn, rewrite the record, read the store, forge its
  inputs and pass any software-only check.
  Only a sandbox around the agent removes them. This arm defines what
  ParleyInn needs from a sandbox, proves it against several sandbox
  technologies, and makes ParleyInn record and show the sandbox state a
  component outside the sandbox supplies, and prefer sandboxed agents,
  without depending on any one technology.
model: opus
depends-on: [2610012322]
---
# Sandboxed agents: the boundary ParleyInn's owner acts rest on

## Placement

This plan is part of the sandbox slice of SRS §12.2: after M1 and ahead of
M2's remaining phases, with no milestone number. Plan 2612141057 is the
slice's other part: the node beside its agent, and how its record leaves.
ParleyInn runs, records and reviews in any sandbox without either; this plan
adds the probe, the unit measurement, and the recording and showing of a
sandbox state; a state loosens nothing before PRV-10. ADR-2612221930
accepts who signs a state and how often a sandbox is measured, and keeps
the launcher (M7) optional.

## Goal

An agent ParleyInn records cannot reach ParleyInn's store, keys or owner
surfaces. Nor can it reach the owner's terminals and browser, the
harness's configuration or ParleyInn's executables. That holds whichever
sandbox technology the user runs. ParleyInn says on every surface whether
it holds for each session.

## Context

Seven persona-review rounds on plan 2610012322's proposal ended in one
finding. Against an unsandboxed agent of the same OS user, no software
check proves who acted. The proposal now demands a per-act WebAuthn
assertion for every widening owner act. After its threat T21 it lists
seven residual risks that only sandboxing removes (OQ-29). The SRS's §6.1 has
since added R8, so the arm covers R1 to R8:

| #   | Residual risk (§6.1)                                                                                        |
| --- | ----------------------------------------------------------------------------------------------------------- |
| R1  | The agent types into the harness's own prompt to approve itself                                             |
| R2  | It edits the harness's settings or hooks, or replaces ParleyInn's executables                               |
| R3  | It writes to, deletes or rolls back `PARINN_HOME`, or signs events with the node's device key or a seat key |
| R4  | It shows a harmless screen while a widening act waits for confirmation                                      |
| R5  | It reads every room from the store or its own room-view component, unenveloped                              |
| R6  | It uses cut acts (stop, deny, a quarantine removing nothing from a restore block); audited, not prevented   |
| R7  | It confirms widening acts, or takes its principal's device seat's room acts, at a terminal, by design       |
| R8  | It appends transcript lines or feeds a hook handler input it made                                           |

The stakeholder's decisions (3 October 2026): sandboxing is a separate
arm, and for an unsandboxed session the residual risks are accepted
rather than fought. The fleets proposal carries the second as OWN-22:
each session's sandbox state, and the owner's recorded acceptance of
the risks it leaves open. This arm supplies what OWN-22 rests on.
ParleyInn likely has to support a range of sandbox technologies. The first
two named are NVIDIA OpenShell and Deno's Claw Patrol. The
[survey](survey.md) places them and the others.

Two shapes of sandbox exist, and they put the record writer in
different places. A tool sandbox, like Claude Code's and Codex's own,
confines the commands the agent runs. The harness and its hooks stay
outside, so ParleyInn's hooks keep their access. A whole-harness sandbox,
like OpenShell, a container or a microVM, confines the harness and its
hooks too. Then the hook that writes the record runs inside, next to
the agent. Where the writer and its key sit is the arm's central
design question.

Reuse first: ParleyInn builds no sandbox of its own. It integrates with
the sandboxes users already run. It states the properties it needs,
tests them and records the result. The witness runs of OWN-18 need a
sandbox too, and use the same adapters.

Invariants touched:

- I2 and I8 rest on the sandbox for owner acts.
- I4 gains the sandbox's egress policy as the place where the agent's
  own network is limited.
- I9 forbids refusing to record an unsandboxed agent, so ParleyInn records
  and labels it instead.

## Tasks

1. Survey the sandbox technologies and what each blocks: tool
   sandboxes (Claude Code, Codex), whole-harness sandboxes (OpenShell,
   devcontainers, Docker or Podman, gVisor, Firecracker or Kata),
   kernel primitives (Landlock, seccomp, bubblewrap, nsjail, macOS
   sandbox-exec), a separate OS user, egress firewalls (Claw Patrol),
   and cloud sandboxes. Done: [survey](survey.md)
2. Write the capability contract: one property per residual risk, a
   way to test each, and where the record writer and its key sit in
   each sandbox shape; in a whole-harness sandbox the agent's tools
   must not reach the writer key, or the writer moves outside. Done:
   [contract](contract.md)
3. Proving slice: a conformance probe that attempts each residual
   attack from inside a sandbox and reports which are blocked, run
   against at least two technologies
4. Sandbox state: a node outside the sandbox records the state a
   launcher, an adapter or the owner supplies for each run it records,
   as `harness_meta`, and every surface shows a run with none as
   unsandboxed. A node inside cannot detect its sandbox and behaves as
   an unsandboxed node. Settle who may vouch for a sandbox, so an agent
   cannot claim one it does not run in: a component outside the sandbox
   (OWN-22; ADR-2612221930 says who), never the agent and never the
   node inside the sandbox. This task's phase builds the state format
   and signer, and measures a state's sign and verify time and the
   shortest mark cadence I9's budgets allow
5. Risk acceptance (OWN-22): the install and Setup flow that names
   each open risk, asks again when the set grows, and lets managed
   policy forbid it
6. The SRS change: requirements and `@pending` scenarios for the
   contract, sandbox state and labelling; T21 scoped by sandbox state;
   OWN-22 carried into the SRS
7. Adapters for the supported set: `parinn install` shows, as a diff,
   the sandbox policy that denies ParleyInn's paths, sockets and the
   owner's terminals; witness runs use the same adapters
8. Egress firewalls: read Claw Patrol's or OpenShell's decisions from
   files as untrusted events in the lane, and decide whether their
   human approvals can appear in Needs you

## Execution

| Phase | Model | Gate                                                                                                                                                         |
| ----- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1     | opus  | In two whole-harness technologies, with fixtures staged outside, the runner reports each risk blocked or open, reproducibly, with phase 1's timings measured |

## Phases

<?catalog
glob:
  - "phase-*.md"
  - "phase-*.result.md"
sort: numeric:n
header: |

  | # | Status | Phase |
  |---|--------|-------|
row-expr: |
  [if result {
    "|  | ↳ | \(summary) |"
  }, if !result {
    "| \(n) | \(status) | [\(title)](phase-\(n).md) |"
  }][0]
footer: |

?>

| #   | Status | Phase                                                    |
| --- | ------ | -------------------------------------------------------- |
| 1   | 🔳     | [A conformance probe for the residual risks](phase-1.md) |
<?/catalog?>

## Acceptance Criteria

- [x] A capability contract names one testable property per residual
  risk R1–R8, and where the record writer sits in each sandbox shape
- [ ] The conformance probe reports, for each supported technology,
  which residual risks it blocks, reproducibly
- [ ] A node outside the sandbox records the sandbox state supplied for
  each run it records; a run with none counts as unsandboxed, and every
  surface shows it as such
- [ ] ParleyInn records an unsandboxed agent rather than refusing it (I9)
- [ ] Build-time evidence still shows that no code the core can
  execute opens a socket or starts a program beyond its own kernel
  worker
- [ ] `mdsmith check .` is clean
