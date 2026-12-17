---
id: ADR-2612141100
title: "A sandbox state is signed outside the sandbox; the launcher is one optional signer"
status: proposed
summary: >-
  ParleyInn runs, records and reviews in any sandbox beside its agent,
  with no launcher. A sandbox state is optional evidence, signed outside
  the sandbox. The launcher is one signer of many. A node inside the
  sandbox signs none and leaves R3, R5 and R8 open. A widening act
  reaches it only if the principal's device key signed it outside. This
  answers OQ-40's sandbox part and waits for a human security reviewer
  (ENG-29).
---
# ADR-2612141100: a sandbox state is signed outside the sandbox

Proposed on 14 December 2026, on the stakeholder's intent of 13
December 2026. ParleyInn runs beside the agent inside any sandbox and
runs the reviews there. The launcher (M7) is an optional label of a
sandboxed run, not a prerequisite. Widening acts come from outside the
sandbox, from the principal's own device.

It is not accepted. It touches how I2's trusted sources read: the
`harness_meta` events "its launcher recorded". So ENG-29 asks for a named
human security reviewer's approval first. This record does not change
the invariant's wording.

## Context

An audit of the SRS, the plans and the decision records on 13 December
2026 found that OWN-22, §12.2, the reference architecture, the boundary
register, OQ-55 and ADR-2610112209 make the launcher the only recorder
of a sandbox state, so every run counts as unsandboxed until M7. That
reads as if running in a sandbox waited for M7. It does not: the core
opens no socket and starts no program (I4), and needs only a home its OS
user owns and `parinn` on the path, so record, recall, pins, restore and
the review run in any sandbox today. Only one thing waits: which risks a
run's sandbox blocks, which widening acts and the trusted sources rest
on (OWN-22, PRV-08).

The audit also found that the sandbox plan (2610031222) was in no
milestone, lacked R8 (§6.1), and let "an adapter outside the sandbox"
vouch, which OWN-22 did not.

When ParleyInn runs inside the sandbox its home, keys and hook handlers
belong to the agent's own OS user in that sandbox. Nothing it records
there can tell the agent's acts from its own (R3, R5, R8).

## Decision

1. **Any sandbox, no label.** Every requirement of the core holds in a
   sandbox with no sandbox state recorded. A run with none counts as
   unsandboxed and is still recorded (OWN-22, I9).
2. **A sandbox signer.** A sandbox state is a `harness_meta` event that
   names the residual risks the sandbox blocks and carries a signature of
   a sandbox signer: a key no process the state covers can read. A
   sandbox signer is the launcher where it runs, a sandbox adapter that
   runs outside the sandbox, or the principal's device, each enrolled
   by a widening principal act made outside the sandbox. The node
   verifies a state and never signs one. The launcher is optional.
3. **A home inside the sandbox.** A node whose home lies inside the
   sandbox the state describes leaves R3, R5 and R8 open for its own
   runs, whatever state is recorded, since the agent reaches that home.
   So it trusts no `user` event, no hook observation and no
   `harness_meta` but a verified sandbox state, and finds no pin
   candidates (PRV-08, PIN-05), as the default already does.
4. **Enrolling a signer.** A signer is enrolled only by an event a device
   key its principal certified signed outside the sandbox, brought in by
   import or sync, never by a terminal act on the node: the agent can type
   there (R7), so a terminal could enroll a key the agent holds. A node
   that holds no such event cannot tell where an act was made, so it
   counts its own terminal as the agent's and accepts no enrollment from
   it. Whether the home lies inside the sandbox is decided the same way:
   it is inside unless a verified state names it outside.
   Before PRV-10 ships, a node inside cannot know the principal's device
   key. So a signer's public key is pinned when the sandbox is created,
   in a place the agent cannot write. The data-flow page names this.
5. **Widening acts from outside.** That node refuses a widening
   principal act made at its own terminal, which the agent can type
   (R7). A widening act reaches it only as an event signed by a device
   key its principal certified, made outside the sandbox and brought in
   by import or sync, and counts only once PRV-10 ships (M7). Before
   that, the node accepts no widening act. Cut and neutral acts stay as
   OWN-11 has them.
6. **The record leaves.** What the node recorded reaches the principal's
   home only as an import of a bundle, a foreign room whose events stay
   untrusted unless this principal's stamp or grant covers them (I8,
   REC-23). That is the way I1 survives a sandbox that disappears.
7. **Placement.** The sandbox plan 2610031222 becomes the sandbox slice,
   after M1 and ahead of M2's remaining phases (§12.2). It carries items 2
   to 5 and the conformance probe; the launcher stays in M7.

## How a sandbox state is used

A sandbox state is the label OWN-22 describes. It is a `harness_meta`
event. It names which residual risks of §6.1, R1 to R8, the run's sandbox
blocks. The SRS uses it in four ways.

1. **It decides which risks count as blocked.** A risk counts as blocked
   only if a recorded state names it and its signer used a key no agent
   can read. With no state, or one that does not verify, the run is
   unsandboxed and leaves every risk open. The run is still recorded.
2. **It decides whether widening acts are allowed.** While any run on
   the node leaves a risk open, a widening act is refused. The principal
   can accept the open risks in a recorded risk acceptance, made at the
   controlling terminal. A verified state shrinks the open set. Managed
   policy can forbid risk acceptance, so that only sandboxed runs allow
   widening acts.
3. **It decides what the node trusts.** A `user` event, a hook
   observation and a pin candidate count as trusted only while no run on
   the node leaves R3 or R8 open (PRV-08, PIN-05). Until OQ-40 closes,
   that is never.
4. **It is shown.** Every surface shows each run's state, or that it has
   none, beside each risk acceptance the run relies on. The acceptance is
   asked for again when the set of open risks grows.

A node whose home is inside the sandbox can never close R3, R5 or R8
with a state, since the agent reaches its home. For that node a state
matters mostly for R1, R2, R4 and R7, the risks to the principal's own
surfaces.

## Who vouches: options and impact

Item 2 names three signers. This table sets each against the intent that
ParleyInn runs in any sandbox, and says what it costs.

| Signer               | Sandboxes covered                     | What it needs                                                                                                         | Evidence and risk                                        | I2 reading                             |
| -------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- | -------------------------------------- |
| Launcher only        | Only those the launcher starts        | M7's launcher, a B1 component with its own threat review                                                              | Measured, but no cloud or CI sandbox someone else starts | None                                   |
| Adapter outside      | One adapter per technology            | A host command that reads a sandbox's policy digest and signs; an adapter that starts programs is a launcher (ENG-16) | Measured per technology; effort grows with each one      | A new signer class, so ENG-29          |
| Owner's device       | Any sandbox, including ephemeral ones | One widening act per policy digest, made on the device                                                                | Not measured: only as good as the owner's claim          | A principal act, already trusted by I2 |
| Node or agent inside | Any                                   | Nothing                                                                                                               | Proves nothing (R3)                                      | Rejected                               |

The data flow and a threat review of each option are in
[the data-flow page](../security/sandbox-state-flow.md).

The recommendation is the owner's device as the baseline, with a launcher
or an adapter adding measured evidence where one exists. A state records
which signer vouched, so a surface shows how strong the claim is. The
baseline covers every sandbox with no adapter written. The probe of plan
2610031222 gives the owner the evidence for the claim. The launcher
stays optional.

## Landing

The SRS, the domain model and the scenarios change only once this record
is accepted by a named human security reviewer (ENG-29). They then take
"sandbox signer" into the model first (`trust-and-flow.md` says "its
measuring component", `record.md` trusts the launcher's `harness_meta`),
reword OWN-22, §4 and OQ-55, and add the scenario steps. Until then the
requirements keep their present text and OQ-40 stays open. The slice's
place in §12.2's order is planning, not a requirement, and is in force.

## Alternatives

- Keep the launcher the only signer. Rejected: a sandbox with no
  launcher would never count as one, and the stakeholder wants the
  launcher optional.
- Let the in-sandbox node sign its own state. Rejected: the agent reads
  every key there (R3), so the state would prove nothing.
- Trust a widening act typed in the sandbox when a state says the
  sandbox blocks R7. Rejected: R7 is the agent at the terminal by
  design; only a device outside it separates the two.

## Consequences

- OQ-40's sandbox part has an answer to approve; its component-key part
  keeps the recommended option, only the core holds keys.
- Rows needing a signed sandbox state no longer wait for the launcher;
  they wait for the sandbox slice and a sandbox signer.
- An in-sandbox node stays in the fail-closed state until the slice
  ships: pins restore, `user` events stay untrusted.
- The invariants need no wording change if the reviewer reads "the
  `harness_meta` events its launcher recorded" as the launcher's, and a
  verified sandbox state as the same class; if not, I2 changes and that
  is a new major version. That is the point for the stakeholder's call.
- ADR-2610112209's line that a signed sandbox state "needs the launcher
  (M7) and OQ-40" is superseded by this record once accepted.
