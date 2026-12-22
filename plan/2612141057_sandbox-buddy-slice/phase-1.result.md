---
n: 1
title: "A run in a sandbox records and restores"
status: "✅"
result: true
summary: >-
  In a cloud container the built parinn records in an owner-only home and
  the restore block after compaction carries the pin. The harness had no
  Claude login, so the compaction was a hook input fed by hand. A fresh
  home also counts two false path_outside_allowed_roots rejections.
---
# Phase 1 handoff

Sandbox: a Claude Code cloud container (Ubuntu 24.04.5), running as
root, `claude` 2.1.355, a `target/debug/parinn` build, and a fresh
`HOME` of mode 700.

## Gate

- `parinn install --yes` showed its diff and registered the hooks and
  the MCP server.
- `claude -p` ran the registered hooks and the MCP server, then stopped
  at "Not logged in". `parinn verify` then passed on the record.
- `parinn pin add`, run under `script` for a terminal, pinned a
  constraint.
- A `SessionStart` input with `source` `compact`, fed to
  `parinn hook SessionStart`, returned a restore block carrying the pin
  verbatim.

Not shown: a compaction by the harness itself. It needs a Claude login,
which waits on the person, so it falls to phase 3's review run. The
plan's first acceptance criterion stays open until then.

## Found

- By design: `pin add` and `risk-acceptance record` refuse without a
  terminal (OWN-12).
- Not yet as OWN-12 says: `pin list`, `event search` and `event expand`
  refuse without a terminal, where OWN-12 has a read-only verb there act
  as a recall tool. Its scenario is still `@pending`. Fixed since, in PR 298.
- `parinn ingest --path` refuses a transcript outside the transcript
  roots when it has no terminal (SEC-18).
- On a fresh home, the first `SessionStart` hook and the MCP server each
  count a `path_outside_allowed_roots` rejection, so `parinn doctor`
  fails. A second run in the same home counts none. The likely cause,
  read from the code and not yet tested, is that the harness has not
  made `~/.claude/projects` yet and a root that does not resolve is left
  out. Every new sandbox starts this way. No fix here.
- `parinn --help` did not list `uninstall`; fixed with this handoff.
