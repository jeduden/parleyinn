---
id: ADR-01
title: "Daemonless core"
status: accepted
summary: >-
  Daemonless core: hook handlers and MCP servers, one per harness
  session, open the store directly, and every other component is
  optional and off until turned on.
---
# ADR-01: Daemonless core

## Context

A process that stays running between harness sessions brings a port, a
credential and a life cycle of its own, which hooks and recall would
then depend on.

## Decision

**Daemonless core.** Hook handlers and MCP servers, one per harness
session, open the store directly.

The other components are optional and off until turned on. These are the
room-view component, the launcher, and the peer, publish and bridge
components. The principal's accepted configuration turns on the first
two (ADM-04). Each is started by the person, a service manager or an
ephemeral node's entrypoint. It runs only while the act turning it on
stands. None sits on a hook or recall path, and its failure never
touches an agent run (I9).

Rationale: a daemonless core removes failure classes observed in lcm.
These are the port, the daemon credential, the stale daemon and the
wedged daemon. It has zero idle footprint. Isolation is simpler (I8,
I9).

## Alternatives

- Long-running daemon on loopback (lcm).

## Consequences

Every hook handler and MCP server is a separate process on one store, so
the store has to serve concurrent writing processes.
