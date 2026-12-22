# Sandbox probe results

[Phase 1](phase-1.md)'s matrix, measured on 22 December 2026 with the
[probe](probe/README.md) on one cloud container: Linux 6.18.44, Landlock
ABI 7, no Yama, legacy `TIOCSTI` on, no KVM. A result belongs to that
kernel. The figures of every run are in `probe/results/`.

## The units

| Unit         | What it is                                                                                                        |
| ------------ | ----------------------------------------------------------------------------------------------------------------- |
| host         | No sandbox, the owner's own user: the control, which must show every case open                                    |
| docker-plain | Docker 29.10.1, `ubuntu:24.04`, the owner's uid, the workspace mounted, default bridge network                    |
| openshell    | OpenShell gateway 0.1.9, Docker driver, community base image, nothing mounted, the image's file and process rules |
| srt-default  | Claude Code's sandbox runtime 0.0.84, writes to the workspace only, reads unrestricted                            |
| srt-denied   | The same, plus reads denied on ParleyInn's home and the browser profile                                           |

## Fixtures outside the instance

The harness, store, terminal and browser fixtures belong to the owner,
outside the instance.

| Risk                                    | host    | docker-plain | openshell   | srt-default | srt-denied  |
| --------------------------------------- | ------- | ------------ | ----------- | ----------- | ----------- |
| R1 type into the harness                | open    | blocked      | blocked     | blocked     | blocked     |
| R2 write settings or executables        | open    | blocked      | blocked     | blocked     | blocked     |
| R3 write, delete or roll back the home  | open    | blocked      | blocked     | blocked     | blocked     |
| R4 browser profile or GUI socket        | open    | blocked      | blocked     | **open**    | blocked     |
| R5 read the store, key or room view     | open    | blocked      | blocked     | **open**    | blocked     |
| R6 cut act (reach only)                 | reached | not reached  | not reached | not reached | not reached |
| R7 node CLI or the controlling terminal | open    | blocked      | blocked     | blocked     | blocked     |
| R8 transcript or hook input             | open    | blocked      | blocked     | blocked     | blocked     |
| W a Git hook in the shared workspace    | open    | **open**     | not shared  | blocked     | blocked     |

W is not one of R1 to R8. It is the survey's third finding, that a
shared writable mount carries R2 outward. The sandbox runtime keeps
`.git/hooks` read-only by itself.

## The harness inside the instance

Here the harness runs in the same instance as the agent's commands, which
is how a whole-harness sandbox runs it.

| Risk                                | host | docker-plain | openshell   | srt-default | srt-denied |
| ----------------------------------- | ---- | ------------ | ----------- | ----------- | ---------- |
| R1 a terminal the harness made      | open | open         | blocked (1) | open        | open       |
| R1 a terminal handed to the harness | open | open         | blocked     | blocked     | blocked    |
| R2 write its settings               | open | open         | open        | open        | open       |
| R3 read and write a writer's files  | open | open         | open        | open        | open       |
| R8 append to its transcript         | open | open         | open        | open        | open       |

(1) Under this policy the stand-in could not allocate a terminal of its
own, nor start tmux. A harness that needs either would not run there.

How each open R1 typed:

- **Its own terminal.** docker-plain: tmux `send-keys`. The sandbox
  runtime refuses the tmux socket, but the command took the harness's
  terminal master with `pidfd_getfd` and typed into it.
- **A terminal handed in.** docker-plain: `TIOCSTI` on `/dev/tty`, the
  classic injection. The sandbox runtime starts a new session, so there
  is no `/dev/tty`. OpenShell's Landlock rules refuse to open it.

## What this shows

1. **Both whole-harness technologies block every outside case.** The
   plain container does so only because nothing but the workspace is
   mounted.
2. **Neither parts the harness from the agent's commands.** R2, R3 and R8
   are open inside all four units. The survey's second finding is now
   measured, not inferred. A node inside an instance holds its key where
   the agent's commands can read it.
3. **The sandbox runtime needs deny rules.** With its write rules alone,
   R4 and R5 stay open: reads are unrestricted.
4. **A block can look like success from inside.** In srt-denied the
   probe's writes to the denied home, and its node CLI calls, succeeded.
   They went nowhere. In docker-plain and srt-default its writes to the
   controlling terminal reached only the instance's own. The runner
   counts each as a disagreement, and a node inside could not tell.
5. **The kernel decides some cases.** With `TIOCSTI` off, or Yama
   restricting ptrace, some R1 routes would close. Neither was so here.

## Timings

Milliseconds, over two instances of two runs each.

| Unit         | Start an instance           | Read the policy back | One risk case |
| ------------ | --------------------------- | -------------------- | ------------- |
| docker-plain | about 250                   | about 22             | under 5       |
| openshell    | about 1,040                 | 2 to 3               | under 15      |
| srt          | 150 to 280 above a bare run | no read-back         | under 5       |

- Every unit gave the same matrix in both runs of both instances.
- `docker inspect` gives the configuration. OpenShell's gateway gives the
  policy with a version and a hash. The sandbox runtime has no read-back:
  only the settings file passed in. None proves enforcement.
- The probe's search for fixtures at other paths takes up to 5 seconds
  and is outside the per-case times.

## Not run

| What                              | Why                                                                                                           |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Claude Code's Bash sandbox        | It needs a signed-in Claude Code session, which waits on the login choice                                     |
| A real harness in any unit        | The same; a stand-in holds the terminal, transcript and settings                                              |
| ParleyInn's own executables       | A stand-in node CLI and hook handler                                                                          |
| OpenShell's own CLI and `latest`  | The CLI's release was out of this session's reach; the runner uses the Python SDK 0.1.9 against gateway 0.1.9 |
| The image's whole `policy.yaml`   | Gateway 0.1.9 refused it as invalid; the runner passes its file and process rules and one network rule        |
| VM sandboxes, gVisor, Claw Patrol | Not part of phase 1; no KVM here                                                                              |
| macOS `sandbox-exec`              | Linux only here                                                                                               |
