---
id: ADR-06
title: "Distribution as a Claude Code plugin"
status: accepted
summary: >-
  Distribution as a Claude Code plugin (hooks and MCP registration)
  plus the core executable; `parinn install` edits settings only as a
  fallback.
---
# ADR-06: Distribution as a Claude Code plugin

## Context

ParleyInn has to register its hooks and MCP server with the harness
without changing harness configuration unasked (I7).

## Decision

**Distribution as a Claude Code plugin** (hooks + MCP registration) plus
the core executable (CON-02). `parinn install` edits settings only as a
fallback.

Rationale: Uses the harness's own extension mechanism; no
harness-configuration change in the default path (I7).

## Alternatives

- Tool rewrites `settings.json` (lcm).

## Consequences

Depends on ASM-07.
