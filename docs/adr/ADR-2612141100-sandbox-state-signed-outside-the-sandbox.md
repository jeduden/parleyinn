---
id: ADR-2612141100
title: "A sandbox state is signed outside the sandbox; the launcher is one optional source"
status: accepted
summary: >-
  ParleyInn runs, records and reviews in any sandbox beside its agent,
  with no launcher. A sandbox state is optional evidence that the core
  of a node outside the sandbox records and signs for an instance it
  learned of from outside. It loosens nothing before PRV-10, and after
  that only for runs that node records, on a unit measurement or claim
  a certified device key endorsed. A node inside cannot tell it is
  inside and behaves as an unsandboxed node. This answers OQ-40's
  sandbox part and sets how often a sandbox is measured. Accepted by its
  named security reviewer (ENG-29), with I2's wording unchanged.
---
# ADR-2612141100: a sandbox state is signed outside the sandbox

Proposed on 14 December 2026, on the stakeholder's intent of 13
December 2026, and revised on 19 December 2026 after two reviews.
ParleyInn runs beside the agent inside any sandbox and runs the reviews
there. The launcher (M7) is one optional source of a sandbox state, not
a prerequisite.

It touches how I2's trusted sources read: the `harness_meta` events "its
launcher recorded". So ENG-29 asks for a named human security
reviewer's approval. Accepted on 20 December 2026 with the approval of
Jan-Eric (GitHub `jeduden`), the named security reviewer, for the record
as written. I2's wording is unchanged; amending it stays open below.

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

When ParleyInn runs inside the sandbox its home, keys, executables and
hook handlers belong to the agent's own OS user in that sandbox. Nothing
it records or derives there can tell the agent's acts from its own: the
agent can replace its executables (R2), rewrite its home (R3) and forge
its inputs (R8). Nor can it tell that it runs in a sandbox at all. And
the core authenticates no process: any process of the OS user can hand
it a file, as PRV-08 says of hook input.

Before PRV-10 ships (M7), I2 trusts no principal act signed by a device
key, so no principal act can yet stand behind a measurement.

## Decision

1. **Any sandbox, no label.** Every requirement of the core holds in a
   sandbox with no sandbox state recorded. A run with none counts as
   unsandboxed and is still recorded (OWN-22, I9).
2. **Only a core outside signs, and only over endorsed input.** A
   sandbox state is a `harness_meta` event that names the residual
   risks the sandbox blocks. The core of a node outside the sandbox
   records it in its own log and signs it with its sandbox signer key,
   which no process the state covers can read. The launcher, an adapter
   and the owner hold no signer key and never write a home. Each only
   hands that core input: the launcher and an adapter a probe's matrix
   or a policy digest, the owner a claim. Since the core authenticates
   no process, a state loosens only on what is trusted already, never
   on which process handed it over. The unit measurement or owner's
   claim it cites counts only once an event signed by a device key the
   principal certified (PRV-10), made outside the sandbox, endorses it
   by digest: a certified key stands behind each unit measurement and
   claim, not behind a signer. The instance binding counts only as item
   8 records it. Whatever else the state carries, such as an adapter's
   digest, is shown beside it and loosens nothing under I2's present
   wording. This keeps OQ-40's recommended option: only the core holds
   keys, and each component passes what it records to the core. No node
   inside a sandbox signs a state of it.
3. **An adapter is not core.** Reading a runtime's effective policy
   needs, for most runtimes, a program start or a socket to the
   runtime. The core may do neither (I4, ENG-16). So an adapter is its
   own component outside B0, with its own entry in the boundary register
   and its own threat review, like the launcher. It hands the core a
   digest as untrusted data (item 2). Which boundary each adapter fits
   is checked per technology.
4. **Only the node that records the run enforces.** A state loosens
   anything only on the node whose core signed it, and only if the
   endorsed measurement or claim it cites lists that node under `homes
   outside`, the nodes whose homes the sandbox's subject cannot write.
   What it loosens depends on where the record writer sits (plan
   2610031222, task 2). With the writer outside, in a tool sandbox or a
   whole-harness sandbox whose transcript and hook input reach a node
   outside (task 2 settles whether any whole-harness technology allows
   that), the run is that node's own, and the state decides which risks
   the run leaves open (OWN-22, PRV-08). With the writer inside, in a
   whole-harness sandbox with the node beside the agent (plan
   2612141057), the node outside has no run there. The record reaches
   it only as an imported foreign room, untrusted (I8), and a state
   loosens nothing about it. It settles only OQ-40's second question
   for that node: the instance's processes stop counting as processes
   of the OS user that no run of the node records, which otherwise
   leave R3 and R8 open for its own runs. Any other state a node holds,
   it shows, marked as not enforced there.
5. **Inside, the unsandboxed residual.** A node cannot tell that it
   runs inside a sandbox, and this record asks it not to. A node inside
   holds no endorsed measurement or claim, since an endorsement needs an
   event a certified device key signed outside (item 6), so it never
   enforces a state. It behaves as any unsandboxed node: every risk
   open, no `user` event or hook observation trusted, no pin candidates
   (PRV-08, PIN-05), and a risk acceptance typed at its terminal
   recorded as OWN-22 has it, naming that the agent can forge it (R7).
   That is the unsandboxed residual, not a refusal. What the node inside
   accepted reaches the principal's home only as an untrusted import
   (item 10), and widens nothing there.
6. **Before PRV-10: provisioned, unendorsed.** Before PRV-10 ships, the
   signer's public key is a provisioning fact, not a principal act: it
   is pinned when the enforcing node is set up, at a path the sandbox's
   subject cannot write. A state verified against it is shown as
   "provisioned, unendorsed". It counts no risk as blocked and unlocks
   nothing I2 or OWN-22 gates. Once PRV-10 ships, a unit measurement or
   claim counts as endorsed when an event signed by a device key its
   principal certified, made outside the sandbox and recorded on the
   enforcing node or brought in by import or sync, endorses its digest;
   never by a terminal act on a node inside, where the agent can type
   (R7).
7. **Widening acts on the enforcing node.** There a widening act and a
   risk acceptance count only from its own controlling terminal (OWN-11,
   OWN-22) or, once PRV-10 ships, as an event signed by a device key the
   principal certified. Cut and neutral acts stay as OWN-11 has them.
8. **A binding is made outside; forgery is open (OQ-40).** A state names the
   sandbox instance it covers by an id minted outside it. The enforcing node
   attributes a run, or in the writer-inside shape the instance alone,
   to an instance only from a record made outside: the launcher's
   `harness_meta` when the launcher created the instance; otherwise an
   act of the principal at that node's controlling terminal naming the
   instance and its run, or, once PRV-10 ships, an event a certified
   device key signed. An id the sandbox exposes inside is a display
   name, not a credential: a weaker sandbox that copies it gets no run
   attributed to the instance, since nothing from inside attributes
   one. A node key is no binding either: the agent holds it. A unit
   measurement or claim names a digest, not an instance, so it is
   reusable by design and binds no run; only the state binds one. The
   signer key is readable by no process of that OS user but the signing
   core; where the platform gives none, no risk counts as blocked. The
   home outside stays readable by that user's other processes; a binding
   one forges is OQ-40's second question, open on every surface.
9. **Every missing, rejected or superseded state is counted.** Each is a counted
   event, logged and shown on every surface (I6). An instance the enforcing node
   recorded with no current endorsed state, or whose state is gone or withdrawn,
   is a `sandbox state missing` event, and its runs count as unsandboxed. A run
   in an imported record that no state the importing node enforces covers is
   counted on import, so a cloud or CI sandbox no component outside recorded is
   counted once its record comes home. So are a state that does not verify, a
   state superseded by a higher serial, two states with one serial (a conflict,
   see "Order"), a drift the launcher or an adapter reports, and the span
   between renewal marks that ends unrenewed. The node inside counts its own
   runs with no enforced state the same way, on its own surfaces. The agent can
   delete a file inside; it cannot hide an absence outside. An instance that no
   component outside recorded and whose record never comes home leaves no count
   outside: that is the unsandboxed residual, counted only inside.
10. **The record leaves.** What the node inside recorded reaches the
    principal's home only as an import of a bundle, a foreign room whose
    events stay untrusted unless this principal's stamp or grant covers
    them (I8, REC-23). Nothing guarantees the bundle leaves before the
    sandbox is torn down: a record not exported first is lost with the
    sandbox, beyond ParleyInn's reach, and I1, which holds "on every node
    that holds its writer's log", then holds on no node. Plan 2612141057
    owns the export; this record adds no guarantee.
11. **Placement.** The sandbox plan 2610031222 becomes the sandbox
    slice, after M1 and ahead of M2's remaining phases (§12.2). It ships
    the probe, the unit measurement, and the recording and showing of
    states; loosening waits for PRV-10. The launcher stays in M7.

## Timing and lifecycle

The [data-flow page](../security/sandbox-state-flow.md) carries how a
state is used, where the probe runs, the cost, a long-lived sandbox and
the re-measure triggers. Every cost is unmeasured; phase 1 of plan
2610031222 measures the probe's part, and a later phase the state's
part, once a state format exists. This record settles four points.

**Two artifacts.** A unit is one sandbox setup: its policy digest, its
technology and version, image, runtime, kernel, the mounts and runtime
flags the technology exposes, the probe's version, the managed policy
in force and the signer key. A *unit measurement* is the probe's matrix
of R1 to R8 for one unit (R6 is audited, not prevented, so never
blocked), taken once in a throwaway instance, never
beside live work, recorded and signed by the core outside, and
endorsed (item 2). A sandbox claim is a unit-level artifact too, with
no matrix. A *sandbox state* is one per instance and mark range: it
cites one unit measurement or claim by digest and adds the instance
id, the signer, a mark range and a serial. That instances of equal
units share one measurement is a hypothesis phase 1 tests: host
settings, mounts and flags can sit outside any digest.

**Who reads.** The core never reads a runtime (I4). Under option A the
launcher reads an instance's policy digest at run start and at each
renewal, and under option B an adapter does; a mismatch is a counted
drift event and the state is not renewed. Under option C nothing reads,
so there is no drift check. A runtime that changes policy in place, as
OpenShell's network policy is described to, then changes unseen.

**Order.** Which state counts is a function of the set of states a
node holds, never of the order they arrived in (I10). For an event,
the state that counts is the one with the highest serial among the
instance's states whose mark range covers the event. A lower serial
is superseded whenever it arrived, as TUF rejects a rollback, and two
different states with one serial are a conflict: both are counted and
neither counts.

**Renewal marks.** The mark source is the enforcing node's own core.
Each renewal it runs records a signed, numbered renewal-mark event in
its own log, whether or not a state follows. A renewal runs when the
principal's own scheduler, outside the sandbox, invokes the core's
command line; ParleyInn starts no program for it (I4). A state issued
at mark k covers an event of that log only when, in the log's causal
order, mark k precedes the event and mark k + 1 follows it. An
event with no later mark is not yet covered. So when marks stop,
coverage stops, and no range outlives its marks; the price is that
an event's coverage settles only at the next mark. Deriving coverage
reads no clock (I10). The scheduler reads the clock of the OS user
outside, which the agent cannot set.

**Still open.** Five points stay open. The mark cadence is the
range's length. An effective policy may not be readable at all for
some technologies; Landlock has no read-back. Task 2 settles whether
any whole-harness technology allows the writer-outside shape. Phase 1
tests whether equal units enforce equally. The I2 reading is under
Consequences. A later phase, once a state format exists, measures the
shortest mark cadence I9's budgets allow.

## Who vouches: options and impact

Item 2 names three sources a core outside signs for. The launcher
covers only the sandboxes it starts. An adapter, one per technology,
reads configuration, not enforcement. The sandbox claim covers any
sandbox, ephemeral ones too, with no measurement and no drift check.
A node or agent inside proves nothing (R2, R3) and is rejected. The
data-flow page has each option's flow and threat review.

The recommendation is the sandbox claim as the baseline, with a
launcher or an adapter adding measured evidence where one exists. A
state records its source and signer, so a surface shows how strong the
claim is. The probe gives the owner the evidence for the claim; it runs
as the agent would, so its own output is evidence for the owner, not
proof. The launcher stays optional.

## Landing

This record landed on 20 December 2026. The model now holds the sandbox
signer, unit measurement, sandbox claim, probe, sandbox setup, sandbox
instance and renewal mark (`trust-and-flow.md`, `places.md`). OWN-22, PRV-08
and PRV-15 carry it, under ENG-29. So do OQ-40 and OQ-55
(`13-open-questions-and-risks.md`) and OWN-22's scenario, still `@pending`.
OQ-40's signer-key part and second question stay open. The slice's place in
§12.2's order is planning, in force. Amended 20 December 2026: terms renamed
(pinned to provisioned, owner's claim to sandbox claim, marker to renewal
mark). 21 December, tighter than accepted: only the core reads the signer key.

## Alternatives

- Keep the launcher the only source. Rejected: a sandbox with no
  launcher would never count as one, and the stakeholder wants the
  launcher optional.
- Let the in-sandbox node sign or enforce its own state. Rejected: the
  agent reads every key there and can replace the checker (R2, R3).
- Let a node decide from its environment that it runs inside a sandbox
  and refuse acts there. Rejected: the agent controls that environment.
  A node enforces only an endorsed state, and with none it behaves as an
  unsandboxed node.
- Trust what the core is handed by the process that handed it.
  Rejected: any process of the OS user can hand the core a file
  (PRV-08); a certified device key stands behind each measurement
  instead.
- Trust a widening act typed in the sandbox when a state says the
  sandbox blocks R7. Rejected: R7 is the agent at the terminal by
  design; only a device outside it separates the two.
- Let a signer pinned before PRV-10 count as endorsed. Rejected: no
  principal act stands behind it, so it would loosen what I2 gates on
  whoever set up the sandbox.
- Probe at every run start. Rejected: its cases are attacks beside live
  work, and equal setups would repeat the same measurement.
- Judge expiry by the node's clock. Rejected: derived artifacts read no
  clock (I10), and the agent can skew a clock of its own OS user.
- A window open until a later mark says it ended. Rejected: with no
  new mark it never ends; coverage needs a mark after the event.
- Reject a state whose serial is not above the last one that arrived.
  Rejected: the result would depend on arrival order (I10).

## Consequences

- OQ-40's sandbox part has an answer to approve; its component-key part
  keeps the recommended option, only the core holds keys.
- Rows needing a signed sandbox state no longer wait for the launcher.
  They wait for the sandbox slice to record and show a state, and for
  PRV-10 for a state to loosen anything.
- A node inside behaves as an unsandboxed node: pins restore, `user`
  events stay untrusted, a risk acceptance typed there names that the
  agent can forge it, and a state there is shown, never enforced.
- I2's trusted sources name "the `harness_meta` events its launcher
  recorded". An adapter is not the launcher, and a state another node's
  core signed is "anything another node produced". So, under I2's
  present wording, only two things loosen anything: a state over this
  node's launcher's own `harness_meta`, and, once PRV-10 ships, what a
  principal act signed by a device key the principal certified covers,
  which item 2 requires behind every measurement and claim. An adapter's
  digest and another node's state are shown only. Whether to amend I2 so
  that a state this node's core signed over an endorsed measurement is a
  trusted source is an open decision for the reviewer; an amendment is a
  design change and a new major version.
- ADR-2610112209's line that a signed sandbox state "needs the launcher
  (M7) and OQ-40" is superseded by this record.
