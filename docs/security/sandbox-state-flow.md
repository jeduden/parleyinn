---
summary: >-
  How a sandbox state moves between processes under each option for
  who vouches (ADR-2612141100): who measures, who reads a digest, who
  signs and when, who enforces it, how it is used, how often a sandbox
  is measured and what that costs, and a threat review of each option.
  A proposal for the named human security reviewer, not a decision.
---
# Sandbox state: data flow and threat review per option

This page supports ADR-2612141100. It is a proposal. A named human
security reviewer decides (ENG-29). It uses the residual risks R1 to R8
of [§6.1](../srs/06a-threat-model.md) and the keys of SEC-10 and PRV-11.
The record's items are cited as "item N".

## Processes and what each holds

| Process                      | Where                          | Keys it holds                                                                     |
| ---------------------------- | ------------------------------ | --------------------------------------------------------------------------------- |
| Agent and harness            | Inside the sandbox             | None. It reaches the files of its OS user.                                        |
| Hook handlers                | Inside, started by the harness | None. They write to the node's home.                                              |
| Node inside (core, MCP, CLI) | Inside, beside the agent       | Seat keys and a device key, all in the agent's reach.                             |
| Sandbox runtime or host      | Outside                        | The policy that confines the agent. It mints the instance id.                     |
| Launcher                     | Outside, B1, optional          | None (OQ-40, option 1). It starts runs, reads digests and hands them to the core. |
| Adapter                      | Outside, its own boundary      | None. It reads a runtime's policy digest and hands it to the core.                |
| Node outside (core)          | Outside, its home out of reach | The one sandbox signer key. It records, signs and enforces states.                |
| Owner's device               | Outside                        | A device key in a platform key store, which endorses a measurement or claim.      |
| Review run                   | Inside, as the agent's tools   | None of its own. It runs as the node's OS user.                                   |

The node inside shares an OS user with the agent. So every key it holds
is in the agent's reach (R3), and the agent can replace its executables
(R2). It cannot tell that it is inside a sandbox, and holds no endorsed
measurement or claim, so it enforces no state and behaves as an
unsandboxed node (item 5). That is the unsandboxed residual: a risk
acceptance typed at its terminal stands as OWN-22 has it, naming that
the agent can forge it, and reaches the principal's home only as an
untrusted import.

## What every option shares

A sandbox state is a `harness_meta` event. It holds the risks claimed
blocked, the digest of the unit measurement or claim it cites, the
instance id, the signer, a marker range and a serial. The `homes
outside` list, the node ids whose homes the subject cannot write, comes
from the endorsed measurement or claim.

1. **One holder, one write path.** The core of the node outside holds
   the only signer key. It alone appends a state, to its own log. The
   launcher, an adapter and the owner hand it input and write no home.
   A copy reaches any other node only by import, shown and not enforced.
2. **Input is not authenticated by its source.** Any process of the OS
   user outside can hand the core a file (PRV-08). So a state loosens
   only on a unit measurement or claim that an event signed by a device
   key the principal certified endorses by digest (PRV-10), and on a
   binding recorded as item 8 says. Before PRV-10 a state shows as
   "pinned, unendorsed" and unlocks nothing.
3. **Binding.** The node outside attributes a run, or in the
   writer-inside shape the instance alone, to an instance only from a
   record made outside: the launcher's `harness_meta`, or the
   principal's act at that node's controlling terminal, or after PRV-10
   an event a certified device key signed. An id read inside is a
   display name. A unit measurement or claim names a digest, not an
   instance, so it is reusable by design.
4. **Who enforces.** Only the node whose core signed the state, for the
   runs it records itself, and only if the endorsed measurement or claim
   lists it under `homes outside`. With the writer inside, that node has
   no run there; the state only stops the instance's processes counting
   as unrecorded processes of the OS user (OQ-40), and the imported
   record stays untrusted (I8).
5. **Counted, never silent.** A missing, withdrawn, unverifiable,
   superseded or conflicting state, a reported drift, an unrenewed
   marker range, and a run in an imported record that no enforced state
   covers are each counted and shown (I6).
6. **Order and time.** For an event, the state with the highest serial
   among those whose marker range covers it counts, whatever order they
   arrived in (I10). A state issued at marker k covers an event only
   when marker k precedes it and marker k + 1 follows it. Markers are
   signed events the enforcing core records at each renewal, in the role
   RFC 9334's epoch IDs play for freshness.

## How a sandbox state is used

A sandbox state is the label OWN-22 describes. It names which residual
risks of §6.1, R1 to R8, the run's sandbox blocks. R6 is audited, not
prevented, so no state names it blocked. On the node that enforces it,
once the measurement or claim it cites is endorsed, the SRS uses it in
four ways.

1. **It decides which risks count as blocked.** A risk counts as blocked
   for an event only if a verified, endorsed, current state names it.
   With no state, or one that does not verify, the run is unsandboxed
   and leaves every risk open. The run is still recorded.
2. **It decides whether widening acts are allowed.** While any run on
   the node leaves a risk open, a widening act is refused. The principal
   can accept the open risks in a recorded risk acceptance, made at the
   controlling terminal of the node outside the sandbox (OWN-11).
   Managed policy can forbid risk acceptance.
3. **It decides what the node trusts.** A `user` event and a hook
   observation count as trusted, and pin candidates are found, only
   while no run on the node leaves R3 or R8 open (PRV-08, PIN-05).
   Until the record is accepted and a state endorsed after PRV-10 names
   R3 and R8 blocked, that is never.
4. **It is shown.** Every surface shows each run's state, its source
   and signer, whether its measurement or claim is endorsed, and the
   marker it is "as of", or that the run has none, beside each risk
   acceptance the run relies on. The acceptance is asked for again when
   the set of open risks grows.

## When it runs and what it costs

Every cost here is unmeasured. Phase 1 of plan 2610031222 measures the
probe's part; a later phase measures the state's part, once a state
format and a signer exist.

| Step               | When                            | Who reads the digest                     | Cost         |
| ------------------ | ------------------------------- | ---------------------------------------- | ------------ |
| Unit measurement   | Once per unit, before any agent | The probe, in a throwaway instance       | Unmeasured   |
| Endorsement        | Once per measurement or claim   | The principal, on a certified device key | Unmeasured   |
| State at run start | Each run                        | Launcher (A), adapter (B), nobody (C)    | Unmeasured   |
| Renewal            | Each marker, while the run runs | Launcher (A), adapter (B), nobody (C)    | Unmeasured   |
| Re-measure         | A unit tuple changes            | The probe, in a new throwaway instance   | As the first |

**Where they run, and who reads.** The probe runs before any agent
starts, in a throwaway instance of the unit, never beside live work:
its cases are attack attempts. The core never reads a runtime (I4).
Under option A the launcher reads the instance's policy digest and
hands it to the core; under option B an adapter does. Under option C
no component reads, so there is no comparison and no drift check: the
state cites the claim and binds the instance, nothing more. The core
compares a digest it is handed with the unit's, then records and signs
the state. Nothing probes during a run.

**Equal units, a hypothesis.** Instances whose unit tuples are equal
would share one measurement only if equal tuples enforce equally. Host
settings and some mounts and flags can sit outside any digest, and
Landlock has no read-back. So phase 1 tests it by measuring two
instances of one unit. Where it fails, a unit needs a wider tuple, or
each instance its own measurement.

**Cost.** For U units, R runs and N renewals, the total is U ×
(instance start + probe run + endorsement) + R × (binding + digest
read + sign + verify) + N × (digest read + sign + verify). A digest
read happens only under options A and B. With a stable setup U stays
small while R grows, if the hypothesis holds.

**A long-lived sandbox.** A state covers one marker range, and the core
renews it at each marker. Under options A and B the launcher or adapter
reads the digest again at each renewal; a mismatch is a counted drift
event, shown on every surface, and the state is not renewed. Under
option C nothing reads, so nothing detects drift. A runtime can change
its policy without a new instance; OpenShell's network policy, for one,
is described as reloadable while a sandbox runs. Between renewals a
state is a claim "as of" its last renewal, a time-of-check-to-time-of-use
gap; every surface says so. When a range ends unrenewed, its risks
reopen, the reopening is counted (I6), the risk acceptance is asked
for again (OWN-22), and the agent is never blocked (I9).

**Re-measure triggers.** Any change to a unit's tuple needs a new unit
measurement, and states citing the old one are not renewed. A widening
the launcher or an adapter reports mid-run, such as a new allowed host
or a command retried outside the sandbox, voids the state at once. A
widening none reports stays unseen until the next read, and under
option C for good.

## Option A: the launcher measures

- **Reads:** the launcher, at run start and each renewal.
- **Signs:** the core of the node outside, over the launcher's reading
  and an endorsed unit measurement. The launcher holds no key.
- **Carried by:** the launcher hands its reading to the core, which
  appends the state to its own log (OQ-40, option 1).
- **Enforces:** that node, for the runs it records.
- **Coverage:** only runs the launcher started.

## Option B: an adapter reads the digest

- **Reads:** the adapter, at run start and each renewal. It is not
  core: it may start a program or open a socket to read the runtime.
- **Signs:** the core of the node outside, over an endorsed unit
  measurement. The adapter's digest is untrusted input: shown beside
  the state, and loosening nothing under I2's present wording.
- **Carried by:** the adapter hands its digest to the core.
- **Enforces:** that node, as in option A.
- **Coverage:** one adapter per technology.

## Option C: the owner claims

- **Reads:** nothing, so no drift check exists.
- **Signs:** the core of the node outside, a state per run citing a
  claim: a unit's digest and the risks claimed blocked. The owner makes
  the claim outside the sandbox. Once PRV-10 ships, an event signed by
  a certified device key endorses it, a widening principal act (OWN-11,
  OWN-12).
- **Carried by:** the core appends the state to its own log.
- **Enforces:** that node, for the runs it records.
- **Coverage:** any sandbox, since no component measures.

## Option D: the node signs its own state

- **Signs:** the node inside, with a key the agent can read.
- **Enforces:** the same node.
- **Coverage:** none that counts. The agent can sign it too.

## Option E: a widening act typed in the sandbox

- **Signs:** nothing. A terminal act is accepted on the typed command.
- **Enforces:** the OWN-22 gate, which only asks for a terminal. The
  agent can type there (R7).

## Threat review per option

Threats use §6.1's names. T21 is same-user self-approval. T22 is device
key compromise. T24 is launcher command execution.

| Option | Spoofing and tampering                                                                    | Replay and drift                                                                | New attack surface                                 |
| ------ | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | -------------------------------------------------- |
| A      | A compromised launcher misreads a digest. T24 applies. The measurement needs endorsement. | Bound to instance, marker range and serial. Drift seen at renewal only.         | A B1 component that starts programs.               |
| B      | A forged or wrong adapter digest is shown only. Configuration is not enforcement.         | Configuration can differ from runtime. Instance, marker range and serial bound. | A non-core component per technology, each trusted. |
| C      | A stolen device key endorses any claim (T22). The owner's claim may be wrong.             | The claim is per unit and reusable; only the state binds an instance. No drift. | None new before PRV-10; a principal act after.     |
| D      | The agent signs and consumes its own state. T21.                                          | None, since the agent chooses.                                                  | None.                                              |
| E      | The agent types the act (R7).                                                             | None.                                                                           | None.                                              |

## Findings for the reviewer

- **Endorsement is the weak point of A, B and C.** Before PRV-10 no
  principal act stands behind a measurement, so nothing loosens.
- **Same-user processes outside stay open.** The signer key and the
  home outside are readable by other processes of that OS user; a
  binding they forge is OQ-40's second question.
- **A node inside enforces nothing and cannot know it is inside.** It
  behaves as an unsandboxed node; that residual reaches the principal's
  home only as an untrusted import.
- **A state is not a stronger receipt.** A result receipt signed by the
  node inside stays an own check (LANE-05). The agent can sign it too.
- **The probe is evidence, not proof.** It runs as the agent would, so
  its output informs the owner and the unit measurement.
- **Option C is weakest in evidence and lowest in cost.** Nothing
  measures or reads the sandbox, so nothing finds drift.
- **Options D and E fail and stay rejected.**
- **Still open:** the marker cadence, whether each runtime's effective
  policy can be read back at all, whether any whole-harness technology
  lets the writer sit outside, whether equal units enforce equally, and
  the I2 reading in the record's Consequences.
