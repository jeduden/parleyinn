---
id: ADR-2612231100
title: "A watch program of the repository traces and locks checks"
status: accepted
summary: >-
  To reuse a check's earlier pass, something has to see which files the
  check read and restrict a later run to them. A watch program that this
  repository owns does both, starting with strace and Landlock. It is no
  ParleyInn component: the core starts nothing and only reads its
  report. The launcher takes this over later, under its own record.
---
# ADR-2612231100: A watch program of the repository traces and locks checks

## Context

ENG-48 and ENG-49 let an earlier pass answer a check while everything it rests
on holds. That needs the check's file-access report and restricted checks. Both
have to be set up in the check's own process before the check starts, so whoever
does it starts a program. SEC-01 and ENG-16 allow the core no program but its
kernel worker.

On 23 December 2026 the stakeholder chose to start with `strace`, on a
card that asked whether to start tying check results to files and with
which watcher. That choice covers the requirement changes, one small
lock library and CI reusing its own earlier passes. A sandbox's results
still decide nothing.

## Decision

1. One watch program, a tooling crate of this repository, runs one
   check under `strace` and writes its file-access report. The check
   script each repository copies and owns calls it (ENG-42). It ships in
   no release and is no component, so the boundary register has no row
   for it.
2. The same program runs restricted checks with Landlock. The crate
   that does it gets its own dependency record when it is linked
   (ENG-18).
3. The core reads the report and the input list and starts nothing (I4).
4. CI reuses a pass only after a trial: it names the checks it would
   skip, runs them all the same and compares, until at least 200
   would-be reuses have none wrong.
5. CI takes the watch program from the default branch (ENG-49).
6. The launcher takes the start over later, under an accepted ENG-29
   record that amends ADR-2611290100.

What `strace` misses, the watch program records or refuses another way, as
ENG-48 requires: the interpreter and loader of each program, a file handed over
already open, an open made through `io_uring` and a process left behind. A
service stays unseen, so only a check entry that declares its answer turns on no
service, clock or chance may reuse a pass. A check that traces itself cannot be
watched, so it always runs.

## Alternatives

- The core watches. Rejected: it may start no program.
- A new watcher component. Rejected: a second program starter against
  SEC-29 and ENG-16.
- The launcher now. Later: SEC-29 and OWN-18 let it run only commands a
  person typed or confirmed.
- `fspy` as the watcher. It cost about 4 to 7% on the unit tests where
  `strace` cost 2.7 to 4.8 times, but it is unpublished, needs a nightly
  Cargo or a downloaded binary, and missed `readlink` and the loader.
  It stays a candidate once those are closed.

## Consequences

- The report is a file the agent can write, so a reused result is the
  author's word, like a result receipt. It never raises the evidence
  class, a change to a code owner's path still runs on CI, and ENG-45's
  checks after landing stand behind it.
- ADR-2611290100 says a receipt's results were captured for exactly
  its tree. This record amends that: a reused pass was captured on
  another tree, is signed as reused, and rests on its input list.
- A restricted check cannot catch a program that carries on when a
  file is refused, as `mdsmith` does for `.gitignore`. Comparing names
  and folders, and the one in ten CI still runs, stand behind it.
- Watching is Linux only, and Landlock is off under gVisor. Where either
  is missing, checks run and nothing is reused.
- Watching is slow, so it happens only for a check with no input list or
  whose restricted check failed.
