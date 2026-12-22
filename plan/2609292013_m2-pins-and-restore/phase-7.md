---
n: 7
title: "The plugin registers the hooks and the MCP server"
status: "✅"
result: false
---
# Phase 7: the plugin registers the hooks and the MCP server

Requirements. ADM-01: ParleyInn is distributable as a Claude Code plugin
that registers its hook handlers and MCP server, together with the core
executable. ADM-17: its commands name the core executable through the
plugin's root variable and carry no home path. Invariant I7: the plugin
needs no settings edit by ParleyInn.

BDD coverage decision: `@ADM-01` drops `@pending` and binds in
`tooling/scenario/tests/bdd/administration_plugin.rs`. `@ADM-02` stays
`@pending` until its plugin steps are bound. No `@S<n>` scenario applies.

Design. `plugin/bundle` holds the manifest, the hook registrations with
the timeouts of §9.1 and the MCP registration; `plugin/launcher.sh`
is the launcher. `plugin/build.sh`
copies it and adds each release target's executable. A plugin has no
per-platform variable, so every registration names `core/parinn`: a shell
script that replaces itself with the executable `uname` calls for, while
Windows starts `core/parinn.exe` beside it (not yet tried on Windows).
The directory is not `bin/`, which claude.ai and Cowork refuse to
install. Publishing the plugin from the release workflow is left to a
later phase.

Gate. `@ADM-01` passes under cucumber; `claude plugin validate` accepts
the built plugin; `mdsmith check .` passes.
