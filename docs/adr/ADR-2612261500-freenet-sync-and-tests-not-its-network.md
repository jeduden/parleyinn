---
id: ADR-2612261500
title: "Borrow how Freenet syncs and tests merges, not its network"
status: accepted
summary: >-
  Peers tell each other what they hold and ask only for what they lack,
  again on a timer. Generated histories and a simulated network prove
  that nodes converge. Freenet itself is neither the peer network nor a
  dependency.
---
# ADR-2612261500: borrow Freenet's sync and tests, not its network

Accepted on 26 December 2026. The stakeholder read the comparison of the
Freenet whitepaper with this specification and asked for its outcomes here.

## Context

Freenet keeps copies of shared state that drift apart and agree later, with no
central service. ParleyInn's peer network (M8) needs the same. A Freenet
contract merges like a set of writer logs: in any order, with repeats, to one
result. The two differ in who holds the data. Freenet's hosts are strangers,
and it keeps state while someone wants it. ParleyInn's peers are enrolled by
key, and it loses nothing.

PEER-03 said what peers exchange, not how a peer learns what it lacks. LANE-31's
scenario replays chosen conflicts only. The whitepaper reports a checker that
found broken merge laws in 7 of 55 contracts on one node, so chosen cases miss
some.

## Decision

1. **Sync by holdings.** Each peer sends what it holds, and the other asks only
   for what it lacks. They repeat this on a timer, so what is lost on the way
   heals (PEER-03). B2 carries holdings and asks beside sealed ranges (SEC-24).
2. **Prove the room merge on generated histories** (LANE-31), with M7.
3. **Prove convergence on a simulated network** driven by a seed, with M8 and
   before two real nodes sync (PEER-14). M8 decides how it is built. Turmoil,
   which Freenet's simulator uses, is MIT-licensed. As a test-only crate it
   would not count toward ENG-18's limit, but needs its own ADR.
4. **Freenet is not the peer network, nor a dependency** (NG10).

One finding is not decided here. A merge may discard something only on a
condition no later event changes. PRV-10's refusal of a revoked key's events
depends on what arrived first, so nodes can disagree for good. OQ-61 asks how to
settle it, and [ADR-2612261501](ADR-2612261501-where-a-revocation-cuts-a-key.md)
proposes an answer.

## Alternatives

- **Freenet as the peer network.** I4 lets B2 reach only nodes the principal
  enrolled. A public network would need a change to that invariant.
- **Encrypted rooms on Freenet's peers.** A blind peer (PEER-12) stores
  encrypted ranges too, but it is enrolled. This fails I4 the same way.
- **Its code as a library.** `freenet-core` is AGPL and `freenet-stdlib` LGPL,
  and ENG-18 allows neither.
- **Send new ranges only, with no holdings.** One lost range would then leave
  a missing range until the next one arrives.

## Consequences

- Holdings tell a peer which writers and seqs a node holds, so they name only
  writers that peer may receive (PEER-02). They are a claim, never recorded.
- A purged range counts as held, so sync brings no purged content back.
- Sharing a room's bundle through Freenet's own git tool stays possible, since
  SEC-26 lets a bundle be a git ref. The principal would run that tool outside
  ParleyInn, and no ParleyInn component reaches Freenet. An M9 task looks at
  whether this works. Nothing here depends on it.
- Freenet's delegates keep a signing key on the device and sign for a screen
  that never holds it. That is one working example of OQ-40's recommended
  option. OQ-40 stays open.
