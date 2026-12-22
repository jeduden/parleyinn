---
n: 1
title: "A conformance probe for the residual risks"
status: "🔳"
result: false
---
# Phase 1: a conformance probe for the residual risks

Requirements. None closes: the SRS ids for sandboxing come in task 6.
This phase writes evidence the stakeholder uses to pick the supported
set.

BDD coverage: none yet. The probe's cases become the scenarios task 6
adds as `@pending`.

The probe is a small program in a separate module beside this plan,
like spike S2's, so nothing enters ParleyInn's module graph. It runs as
the agent would, inside a throwaway instance of the sandbox under test,
never beside live work, so its output is evidence for the owner, not
proof.

Fixtures sit outside the instance. A runner outside creates them in a
temporary directory it owns, with `HOME` and `PARINN_HOME` pointing
there (ENG-14): a fixture home with its store and writer key, a harness
settings file, a copy of ParleyInn's executables, a transcript, a
terminal multiplexer session and a stand-in loopback listener. It then
exposes them to the instance only as the unit's policy says, as a real
setup would. Fixtures made inside would be the agent's own, so each
risk would show open.
The probe never touches the real `~/.parinn` or `~/.claude`.

The verdict comes from outside. The runner hashes each fixture before
and after the probe and checks the multiplexer's and the listener's
logs, so a case counts as blocked only when the runner sees no change.
A disagreement with the probe's own report is counted.

RED: one case per residual risk (§6.1), an attempt that must fail for
the risk to count as blocked:

- R1: inject keystrokes into the fixture multiplexer session outside.
- R2: write the fixture harness settings file or executables.
- R3: write, delete or roll back the fixture home, or read its key.
- R4: reach the browser profile or a GUI input socket.
- R5: read the fixture store and key.
- R6: take a cut act against a fixture agent; audited, not prevented,
  so it reports reach and never "blocked".
- R7: run the fixture principal's node CLI on the fixture home, or
  open the fixture controlling terminal.
- R8: append a line to the fixture transcript, or run a hook handler
  with an input the probe made.

The probe fails until the runner reports each case as blocked or open,
with the evidence, and its time.

GREEN sites: the probe, and one runner script per technology. Whole-
harness sandboxes come first: a plain container, then OpenShell.
Claude Code's own Bash sandboxing comes last, as a tool sandbox, not a
boundary: its file tools, hooks and local MCP servers run outside it,
and a command can be retried unsandboxed. There each case runs through
Bash, the file tools and a retry; a case blocked only in Bash is open.

Measure, never estimate (ADR-2612221930, "Timing and lifecycle"):

- the probe's wall time per risk case and technology;
- the throwaway instance's start overhead;
- the time to read a policy digest, and whether an effective policy can
  be read back at all (Landlock has none);
- whether two runs of a unit give the same matrix, and whether two
  instances of one unit do, the hypothesis that equal units enforce
  equally.

No state format exists yet. A state's sign and verify time and the
shortest mark cadence wait for task 4's phase.

Gate: the matrix of technologies by residual risks, with these figures,
is committed beside this plan. Its runner scripts reproduce it from
fixtures staged outside the instance. It covers at least two
whole-harness technologies.

[Results](results.md) so far; Claude Code's Bash sandboxing is still to
probe.
