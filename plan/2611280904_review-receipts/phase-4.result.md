---
n: 4
title: "Trials on an ephemeral node"
status: "✅"
result: true
summary: >-
  The locked claude runs under the node's model access, an unprivileged
  user in its own process tree cannot read the key or the home, and the
  checks and a review fit side by side on four cores. The checks must
  run as that user: as root, four tests that CI passes fail, and the
  toolchain must be readable by it.
---
# Phase 4 handoff

Node: four cores, 15 GB, running as root, `claude` 2.1.332. CI locks
2.1.312 in `.github/actions/claude-code/action.yml`.

## Trial 1: the locked claude

- `npm install --prefix DIR @anthropic-ai/claude-code@2.1.312` took 4 s
  and `DIR/node_modules/.bin/claude --version` printed 2.1.312.
- With a temporary `HOME` and `CLAUDE_CONFIG_DIR`, `claude -p` answered
  under the node's own model access (its environment, no login file).
- Consequence: the node's `claude` is not CI's. `review-run` keys each
  answer by the `claude` version (key tests read it), so phase 5 must
  install the locked version, as above, and never use the node's.

## Trial 2: an unprivileged user in its own process tree

Command: `unshare --pid --fork --mount-proc --kill-child setpriv
--reuid=chk --regid=chk --init-groups env -i ... bash -c ...`.

- The tree saw 4 processes and 5 environment variables; a mode 700
  directory holding a key file was refused, and `/root` was refused.
- A background `sleep` the check started was gone after it ended.
- With `--net` added the check reached no network (curl answered 000).
- The confinement is a command line the check script template adds.

## Trial 3: checks and review side by side

- `scripts/ci-local.sh --full` alone, cold build: 10 min 5 s as root.
- With `scripts/review-local.sh` started at the same moment, warm
  build: checks 5 min 29 s, review 72 s. The review approved a
  plan-only change for 0.07 USD; two agents ran. Four cores held both.
  The review was small: a code diff dispatches more agents, so this
  bounds the load below, not above. The cold and warm checks differ by
  the build cache, so the two timings do not isolate contention.
- Consequence: no contention showed; the gate's wall time stays the
  checks' (about 5 min warm).

## Found

- As root, `ci-local --full` fails three of the `administration` unit
  tests and `repository`'s `a_fifo_for_the_dot_git_file_does_not_stall`;
  CI passes them. As the unprivileged user, in a copy of the checkout,
  `cargo test -p repository --test hostile` passed 20 of 20 and
  `cargo test -p administration --lib` passed 247 of 247. So the checks
  must run as that user, not as the node's root.
- That user must read the toolchain and a registry cache. Here both sat
  under `/root` (mode 700), so cargo was refused until the sysroot and
  `~/.cargo/registry` were copied out. Phase 10's check script
  template, or the node's setup, must provide them.

## Next

- Phase 10 (make the receipt answer), then phase 11. Phase 5 installs
  the locked `claude`.
- The launcher taking over starting checks (ENG-29) is not needed for
  these results.
