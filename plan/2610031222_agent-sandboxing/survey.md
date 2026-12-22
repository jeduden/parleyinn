# Sandbox survey

Task 1 of the [plan](plan.md), read on 22 December 2026 from each
project's documentation. Nothing here was run or tested: what a
technology blocks is a reading of its documents until the probe of
[phase 1](phase-1.md) measures it. R1 to R8 are the residual risks of
§6.1.

## Findings

1. **A tool sandbox is not a boundary.** Claude Code's own page says so:
   file tools, hooks and local MCP servers run outside it, and a command
   can be rerun unsandboxed.
2. **An outer boundary does not part the harness from its tools.** This
   is the survey's inference, not a documented claim. Inside a container
   or microVM the harness, its hooks and the agent's commands share one
   policy. The harness must write its transcript, so the agent's commands
   can too (R8). A node there holds its keys in their reach (R3). A
   harness terminal inside is in reach (R1). Parting them takes a second
   layer inside, such as a tool sandbox or a second OS user. The initial
   survey's R1 and R8 readings for OpenShell hold only with such a layer.
3. **A shared workspace carries R2 outward.** A writable mount lets the
   agent change files the host later runs, such as Git hooks and harness
   settings.
4. **Convenience forwards host authority.** Docker Sandboxes forward the
   SSH agent by default. VS Code shares Git credentials with a dev
   container, and users report its IPC sockets running host commands.
5. **Reading the effective policy back differs.** OpenShell prints it,
   with numbered revisions and no documented digest. A Landlock ruleset
   has no documented read-back.
6. **Egress decisions are not a dependable file.** Claw Patrol keeps them
   in its gateway's database. OpenShell's export is best-effort and can
   be lost with the sandbox. Task 8 has to allow for both.

## What each confines

| Technology                  | Shape                  | Files                   | Network                  | Kernel  | Policy read-back   |
| --------------------------- | ---------------------- | ----------------------- | ------------------------ | ------- | ------------------ |
| Claude Code Bash sandbox    | tool                   | shell writes, few reads | proxy, by host           | shared  | settings files     |
| Claude Code sandbox runtime | whole harness          | yes                     | denied by default        | shared  | its settings file  |
| Codex sandbox               | tool                   | writes to workspace     | off by default           | shared  | config files       |
| OpenShell                   | whole harness          | Landlock                | supervisor, by policy    | driver  | `policy get`       |
| Container, dev container    | whole harness          | mounts                  | added firewall only      | shared  | runtime inspection |
| gVisor                      | runtime under them     | mounts                  | added firewall only      | its own | runtime inspection |
| Kata, Firecracker           | VM under them          | share or block device   | added firewall only      | its own | runtime inspection |
| Docker Sandboxes            | whole harness, microVM | shared workspace        | host proxy, by rule      | its own | not found          |
| Landlock, seccomp           | primitive              | Landlock only           | Landlock: ports          | shared  | none documented    |
| bubblewrap, nsjail          | primitive              | namespaces              | namespace                | shared  | the arguments      |
| macOS `sandbox-exec`        | primitive              | yes                     | yes, coarse              | shared  | the profile        |
| Separate OS user            | account                | file modes              | no                       | shared  | file modes         |
| Claw Patrol                 | egress only            | no                      | by request, wrapped tree | shared  | its HCL file       |
| Cloud session               | vendor's machine       | the whole machine       | proxy, allowlist         | its own | vendor settings    |

"Read-back" names what a component outside could digest. None of these
proves the policy is the one enforced.

## Tool sandboxes

- **Claude Code.** Seatbelt on macOS, bubblewrap on Linux and WSL2; off
  until turned on. It covers the shell tools and their children. Reads
  stay broad. Auto and bypass modes can approve an unsandboxed rerun
  with no prompt. Managed settings can forbid that rerun
  (`allowUnsandboxedCommands`). Sandboxed writes to harness settings,
  `.git/hooks` and most of `~/.claude` can fail, but the file tools
  answer to permission rules, not the sandbox. So R2, R3, R5 and R8 are
  open through the file tools unless rules deny them, and rules are not
  the OS boundary.
- **Codex.** Seatbelt, bubblewrap on Linux, and a Windows sandbox.
  Modes `read-only`, `workspace-write` and `danger-full-access`;
  approvals let a command leave. `.git`, `.agents` and `.codex` stay
  read-only inside a writable workspace. MCP servers have their own
  controls. Whether hooks run outside is not in the official pages read;
  third-party reports say they do.

## Whole-harness sandboxes

- **Claude Code sandbox runtime** (`srt`, beta). The same OS primitives
  around the whole process, so file tools, hooks and MCP servers are
  inside. Missing from the initial list, and the cheapest candidate on a
  developer's machine. On Linux its deny list is built at launch.
- **NVIDIA OpenShell.** Drivers for Docker, Podman, Kubernetes and a VM.
  A supervisor outside the boundary decides; Landlock and seccomp
  enforce on Linux. Filesystem and process policy are fixed at creation,
  network policy reloads in place, and a global policy replaces every
  sandbox's. The agent can propose network rules only if that setting is
  on, and auto-approval is off by default. Host mounts are opt-in and
  documented as able to bypass the policy. Logs: the gateway keeps 2,000
  lines in memory, and the supervisor's files go with it.
- **Containers and dev containers** (Docker, Podman). The boundary is
  what is mounted and passed in: a mounted host socket or directory is
  host reach. The network is open unless a firewall is added, as the
  Claude Code example dev container does. Rootless modes lower what an
  escape gets. The shared kernel is the limit.
- **gVisor, Kata, Firecracker.** Isolation under a container, not a
  policy of their own: they narrow the host kernel an escape can reach
  and leave mounts as configured. gVisor's own page excludes side
  channels and exposed host services. Firecracker offers block devices,
  no shared filesystem, and filters no egress. Kata's shared filesystem
  had escape advisories in 2026.
- **Docker Sandboxes** (`sbx`). A microVM with its own Docker daemon,
  and a host proxy that injects credentials. A direct workspace mount is
  read-write; clone and mountless modes avoid that. Host-side stdio MCP
  servers run outside the VM.

## Kernel primitives

- **Landlock** adds rules that a process cannot lift, unprivileged. Its
  reach depends on the kernel's ABI version: TCP ports from 4, abstract
  sockets and signals from 6, pathname UNIX sockets only from 9. A probe
  result therefore belongs to one kernel.
- **seccomp** filters system calls and cannot read a path argument. The
  kernel documentation says it is not a sandbox by itself.
- **bubblewrap** and **nsjail** build namespaces from their arguments;
  the protection is those arguments. bubblewrap needs `--new-session` or
  a seccomp rule against `TIOCSTI`, or the agent can type into the
  outer terminal (R1).
- **`sandbox-exec`** is deprecated by Apple, still works, and is what
  Claude Code and Codex use on macOS.

## A separate OS user

File modes keep the agent out of the owner's home, store, keys and
terminals (R2, R3, R5, R7), and it needs no container. It needs root to
set up, limits no network, and shares the kernel. It parts the agent
from the owner, not from a harness running as the same new user
(finding 2). How a node outside reads that user's transcript and hook
input is task 2's question.

## Egress firewalls

Claw Patrol (MIT) confines network actions only, so it adds to a sandbox
and replaces none. `clawpatrol run` wraps one process tree, in a network
namespace on Linux and a Network Extension on macOS; its documentation
calls that the path of least resistance, not a jail. Its audit log is in
the gateway's state database and dashboard; its `log_path` file is not an
audit log. The gateway belongs on another host or under another user.
OpenShell's supervisor covers the same role inside OpenShell.

## Cloud sandboxes

Claude Code cloud sessions run in a vendor VM, with a network proxy and a
Git proxy that keeps the real token outside. Codex cloud tasks run in a
managed environment with internet off by default. The owner's terminals
and home are not there, but the node is inside, so it is the writer-inside
shape of ADR-2612141100: only a sandbox claim can describe it.

## For phase 1

- Plain container then OpenShell, as phase 1 has them, still cover two
  whole-harness technologies. The sandbox runtime is a third to add if
  the stakeholder wants a no-Docker candidate.
- Phase 1's R1 and R8 cases should also attack a harness terminal and
  transcript inside the instance, or finding 2 goes unmeasured.
- Record the kernel and Landlock ABI with every matrix.

## Sources

| Source                               | Page                                                                                             |
| ------------------------------------ | ------------------------------------------------------------------------------------------------ |
| Claude Code sandboxing               | <https://code.claude.com/docs/en/sandboxing>                                                     |
| Claude Code sandbox reference        | <https://code.claude.com/docs/en/sandbox-reference>                                              |
| Claude Code sandbox environments     | <https://code.claude.com/docs/en/sandbox-environments>                                           |
| Codex sandboxing                     | <https://learn.chatgpt.com/docs/sandboxing>                                                      |
| Codex hooks                          | <https://learn.chatgpt.com/docs/hooks>                                                           |
| Codex permissions                    | <https://developers.openai.com/codex/permissions>                                                |
| OpenShell architecture               | <https://docs.nvidia.com/openshell/about/architecture>                                           |
| OpenShell policies                   | <https://docs.nvidia.com/openshell/how-it-works/policies/manage-policies>                        |
| OpenShell policy advisor             | <https://docs.nvidia.com/openshell/latest/how-it-works/policies/advisor>                         |
| OpenShell logging                    | <https://docs.nvidia.com/openshell/latest/observability/logging>                                 |
| OpenShell runtimes                   | <https://docs.nvidia.com/openshell/how-it-works/sandboxes/runtimes>                              |
| Docker Sandboxes isolation           | <https://docs.docker.com/ai/sandboxes/security/isolation/>                                       |
| VS Code dev containers               | <https://code.visualstudio.com/docs/devcontainers/containers>                                    |
| User report on dev container sockets | <https://www.danieldemmel.me/blog/coding-agents-in-secured-vscode-dev-containers>                |
| gVisor security                      | <https://gvisor.dev/docs/architecture_guide/security/>                                           |
| Firecracker design                   | <https://github.com/firecracker-microvm/firecracker/blob/main/docs/design.md>                    |
| Kata threat model                    | <https://github.com/kata-containers/kata-containers/blob/main/docs/threat-model/threat-model.md> |
| Kata advisory GHSA-rr59-xxvx-96qr    | <https://github.com/advisories/GHSA-rr59-xxvx-96qr>                                              |
| Kata advisory GHSA-2gv2-cffp-j227    | <https://github.com/advisories/GHSA-2gv2-cffp-j227>                                              |
| Landlock                             | <https://docs.kernel.org/userspace-api/landlock.html>                                            |
| seccomp filter                       | <https://docs.kernel.org/userspace-api/seccomp_filter.html>                                      |
| bubblewrap                           | <https://github.com/containers/bubblewrap>                                                       |
| nsjail                               | <https://github.com/google/nsjail>                                                               |
| Claw Patrol, at commit 8264fca       | <https://github.com/denoland/clawpatrol>                                                         |
