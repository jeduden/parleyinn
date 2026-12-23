---
id: ADR-2612231036
title: "Locking a check to its files: Linux Landlock through landlock"
status: proposed
scope: dependencies
summary: >-
  A tool in the repository's tooling runs a planned check able to open
  only the files recorded for it, through Linux Landlock and the
  landlock crate. Tooling only: nothing links into a shipped
  executable. Proposed until a manifest requires the crate.
---
# ADR-2612231036: File locks through landlock

## Context

To reuse a planned check's pass, the tooling needs the list of files
the check reads. Watching a run with `strace` finds them, but slows it.
A run that can open only the listed files is fast, and fails when the
check needs a file the list lacks.

Linux Landlock does this without root or a mount: a process restricts
itself and its children, the names stay visible, and opening an
unlisted file is refused. A prototype on kernel 6.18 ran four sets of
tooling tests, left each of the 793 files they opened out once, and saw
every one of those runs fail.

On 23 December 2026 the stakeholder chose to build this, which includes
one small library for the lock.

## Decision

| Module     | Purpose                                                                                                             | License           | Maintenance                                                                                                                 |
| ---------- | ------------------------------------------------------------------------------------------------------------------- | ----------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `landlock` | Restricts the process that starts a planned check to the files recorded for it, on Linux, in the repository tooling | MIT OR Apache-2.0 | 0.4.8 of 20 November 2026, four releases in 2026; from the Landlock project; its one crates.io owner maintains Landlock too |

The crate's default is best effort: on a kernel without a right, it
drops the right and goes on. The tooling instead requires each right it
asks for (`CompatLevel::HardRequirement`) and treats a lock that is not
fully enforced as no lock: such a run proves nothing about the list.

## What it brings

`landlock` depends on `libc`, `enumflags2` and `thiserror`, all MIT or
Apache-2.0. With their macro crates the tree adds three crates to
`Cargo.lock`: `landlock`, `enumflags2` and `enumflags2_derive`. It has
no build script and compiles no C. Its system calls are `unsafe` code
inside the crate; the workspace's `unsafe_code = "forbid"` still holds
for ParleyInn's own. It asks for Rust 1.77, and the workspace pins
1.99.0.

`enumflags2` has one advisory, GHSA-qvc4-78gw-pv8p, fixed in 0.7.7;
0.7.12 is current. OSV listed none for `landlock`, `libc` or
`thiserror` on 23 December 2026.

No independent audit of `landlock` was found. A fault in it could let a
locked run open an unlisted file, so the change that adds it keeps a
test that such an open is refused.

## Alternatives

- **The three system calls through `libc`.** No new crate, but ParleyInn
  would write `unsafe` code, which the workspace forbids, and keep the
  kernel's structures and versions itself.
- **`bubblewrap`.** An external program that hides files with mounts.
  It needs user namespaces, which some hosts refuse an ordinary user,
  and a hidden file looks absent, so a check can pass without it.
- **`extrasafe` or `nono`.** Both build on `landlock` and add seccomp
  or signing and key handling the tooling does not need.
- **`birdcage`.** GPL-3.0, off ENG-18's allow-list.
- **No lock; watch every run.** No dependency, but every run pays for
  `strace`.

## Consequences

- Only the repository tooling may use it. No crate under `crates/`
  links it, so it does not count toward ENG-18's thirteen.
- Where the kernel has no Landlock, as on macOS, Windows and gVisor by
  default, there is no locked run.
- The lock covers opening files. A name looked up and found absent, a
  folder listed and a file only `stat`-ed are recorded apart from it.
- The change that adds the crate to a manifest marks this ADR
  accepted; an accepted one with no manifest entry fails ENG-18's
  check.
