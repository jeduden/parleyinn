#!/usr/bin/env bash
# Air cloud environment startup for ParleyInn.
#
# Installs the system packages the build and the end-to-end suite need,
# installs the pinned tools through scripts/setup-tools.sh (the one
# install path, docs/tooling.md), and puts them on PATH for later
# shells. In the warmup run (AIR_STARTUP_MODE=warmup) it also fetches
# the crates and compiles the workspace and its tests, so the snapshot
# holds a warm target/ directory, then runs healthcheck. A task run
# only does the cheap, idempotent steps and returns promptly.
set -euo pipefail

if [ "${AIR_STARTUP_MODE:-}" = warmup ]; then WARMUP=1; else WARMUP=; fi

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
log() { echo "startup: $*"; }

# --- system packages -------------------------------------------------
# build-essential: the bundled SQLite and other C code; strace: the
# end-to-end suite's confinement (ENG-12); jq: setup-tools.sh and CI
# scripts.
need=()
command -v cc >/dev/null || need+=(build-essential)
command -v pkg-config >/dev/null || need+=(pkg-config)
command -v strace >/dev/null || need+=(strace)
command -v jq >/dev/null || need+=(jq)
command -v curl >/dev/null || need+=(curl ca-certificates)
command -v git >/dev/null || need+=(git)
if [ "${#need[@]}" -gt 0 ]; then
  log "installing apt packages: ${need[*]}"
  sudo apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "${need[@]}"
  log "apt packages installed"
fi

# The end-to-end suite starts the core in a user namespace of its own;
# AppArmor may refuse unprivileged user namespaces (see ci.yml).
if [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 ||
    log "warning: could not allow unprivileged user namespaces"
fi

# --- pinned tools ----------------------------------------------------
# setup-tools.sh verifies mise against scripts/mise.sha256 and installs
# mise.lock (+ mise.dev.lock); --profile writes the PATH block to the
# top of ~/.bashrc. It is idempotent and quick once the tools exist.
log "installing pinned tools (MISE_ENV=dev scripts/setup-tools.sh)"
MISE_ENV=dev scripts/setup-tools.sh --profile
log "pinned tools installed"

# Login shells read only the first of these files; make it load the
# same block via an env file of our own.
envfile=$HOME/.parleyinn-env.sh
sed -n '/^# parleyinn setup-tools$/,/^# end parleyinn setup-tools$/p' "$HOME/.bashrc" > "$envfile"
marker='# parleyinn-env'
line="[ -f \"$envfile\" ] && . \"$envfile\" $marker"
profile=
for f in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
  if [ -f "$f" ]; then profile=$f; break; fi
done
profile=${profile:-$HOME/.profile}
grep -qF "$marker" "$profile" 2>/dev/null || echo "$line" >> "$profile"

# shellcheck disable=SC1090
. "$envfile"

# mdsmith's merge driver, once per clone (CLAUDE.md, development.md).
mise exec -- mdsmith merge-driver install >/dev/null 2>&1 ||
  log "warning: mdsmith merge-driver install failed"

log "fetching crates"
cargo fetch --locked
log "crates fetched"

# --- warm build caches (warmup only) ---------------------------------
if [ -n "$WARMUP" ]; then
  log "building release parinn and calibrate (used by the end-to-end tests)"
  cargo build --release --locked -p parinn -p calibrate
  log "compiling the workspace's tests"
  cargo test --workspace --locked --no-run
  log "build caches warm"
fi

healthcheck() {
  log "healthcheck: toolchain"
  rustc --version
  cargo --version
  mdsmith version
  frit version
  log "healthcheck: core runs"
  cargo run --locked -q -p parinn -- version
  log "healthcheck: specification gates"
  cargo test --locked -q -p srs --test gates
  log "healthcheck: end-to-end smoke under a decoy HOME (ENG-14)"
  local decoy
  decoy=$(mktemp -d)
  HOME=$decoy CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup} \
    cargo test --locked -q -p parinn --test e2e_parinn
  rm -rf "$decoy"
  log "healthcheck: mdsmith check"
  mdsmith check .
  log "healthcheck: passed"
}

if [ -n "$WARMUP" ]; then healthcheck; fi
log "done"
