---
summary: >-
  How a sandbox state moves between processes under each option for
  who vouches (ADR-2612141100): who signs it and when, who consumes it
  and checks the signature, and a threat review of each option. A
  proposal for the named human security reviewer, not a decision.
---
# Sandbox state: data flow and threat review per option

This page supports ADR-2612141100. It is a proposal. A named human
security reviewer decides (ENG-29). It uses the residual risks R1 to R8
of [§6.1](../srs/06a-threat-model.md) and the keys of SEC-10 and PRV-11.

## Processes and what each holds

| Process                      | Where                          | Keys it holds                                             |
| ---------------------------- | ------------------------------ | --------------------------------------------------------- |
| Agent and harness            | Inside the sandbox             | None. It reaches the files of its OS user.                |
| Hook handlers                | Inside, started by the harness | None. They write to the node's home.                      |
| Node (core, MCP server, CLI) | Inside, beside the agent       | Seat keys, device key of that node, in the agent's reach. |
| Sandbox runtime or host      | Outside                        | The policy that confines the agent.                       |
| Launcher                     | Outside, B1, optional          | Starts and hosts runs. Holds no key (OQ-40, option 1).    |
| Owner's device node          | Outside                        | The owner's device key in a platform key store.           |
| Review run                   | Inside, as the agent's tools   | None of its own. It runs as the node's OS user.           |

The node inside shares an OS user with the agent. So every key it holds
is in the agent's reach (R3). It can verify a signature. It can sign
nothing that proves a fact about the sandbox.

## What every option shares

A sandbox state is a `harness_meta` event. It holds the set of risks
blocked, a policy digest, a run and node binding, an expiry and a
signature. Every option answers four questions the same way.

1. **Trust anchor.** The node needs a public key the agent cannot
   replace. Before PRV-10 ships, the principal's device key is not
   known to a node inside. So the anchor is pinned when the sandbox is
   created: in the image, a read-only mount or the launch environment.
   An anchor the agent can write proves nothing.
2. **Binding.** The state names the run and the node it covers, and an
   expiry. Without them a state replays into another sandbox.
3. **Consumers.** Three consume it and check the signature against the
   anchor: the trust derivation (PRV-02, PRV-08, PIN-05), the widening
   gate of OWN-22, and every surface that shows a run's state.
4. **Imports.** A state arriving in the owner's home with an imported
   record counts as untrusted data there (I8). Only the owner's own
   signers count.

## Option A: the launcher signs

- **Signs:** the host core, at run start, over the launcher's
  measurement. The launcher passes the measurement and holds no key.
- **Carried by:** the launcher writes it into the node's home through a
  mount. The agent can delete the file. It cannot forge the signature.
- **Consumes and checks:** the node inside, at ingest and at each trust
  derivation, against the pinned anchor.
- **Coverage:** only runs the launcher started.

## Option B: an adapter signs

- **Signs:** the host core, when an operator runs an adapter command
  that reads the sandbox's policy digest. It starts nothing.
- **Carried by:** a file in a read-only mount, or an import.
- **Consumes and checks:** the node inside, as in option A.
- **Coverage:** one adapter per technology.

## Option C: the owner's device signs

- **Signs:** the device key, in a widening principal act made at the
  owner's terminal outside the sandbox (OWN-11, OWN-12). It names a
  policy digest, the risks claimed blocked and an expiry.
- **Carried by:** an imported event, or a file in a read-only mount.
- **Consumes and checks:** the node inside, against the pinned device
  key. Once PRV-10 ships, against a certified device key.
- **Coverage:** any sandbox, since no component measures.

## Option D: the node signs its own state

- **Signs:** the node inside, with a key the agent can read.
- **Consumes and checks:** the same node.
- **Coverage:** none that counts. The agent can sign it too.

## Option E: a widening act typed in the sandbox

- **Signs:** nothing. A terminal act is accepted on the typed command.
- **Consumes and checks:** the OWN-22 gate, which only asks for a
  terminal. The agent can type there (R7).

## Threat review per option

Threats use §6.1's names. T21 is same-user self-approval. T22 is device
key compromise. T24 is launcher command execution.

| Option | Spoofing and tampering                                                     | Replay and drift                                                            | New attack surface                            |
| ------ | -------------------------------------------------------------------------- | --------------------------------------------------------------------------- | --------------------------------------------- |
| A      | A compromised launcher claims any state. T24 applies.                      | Bound to run and expiry. A policy change after start is not seen.           | A B1 component that starts programs.          |
| B      | A wrong adapter reads config, not enforcement.                             | Config can differ from runtime. Digest and expiry bound it.                 | An adapter per technology, each trusted code. |
| C      | A stolen device key signs any state (T22). The owner's claim may be wrong. | Bound to digest and expiry. The owner can claim more than the sandbox does. | None new. It reuses a principal act.          |
| D      | The agent signs and consumes its own state. T21.                           | None, since the agent chooses.                                              | None.                                         |
| E      | The agent types the act (R7).                                              | None.                                                                       | None.                                         |

## Findings for the reviewer

- **The trust anchor is the weak point of A, B and C.** Each needs a
  public key pinned outside the agent's reach. A pin in a writable path
  is no pin. This needs a requirement before any option ships.
- **A state never closes R3, R5 or R8 for a node inside the sandbox.**
  The agent can reach its home. States matter for R1, R2, R4 and R7.
- **A state is not a stronger receipt.** A result receipt signed by the
  node inside stays an own check (LANE-05). The agent can sign it too.
- **Option C is weakest in evidence and lowest in cost.** Nothing
  measures the sandbox. The claim is the owner's. It needs no new
  component, and I2 already trusts principal acts.
- **Options D and E fail and stay rejected.**
