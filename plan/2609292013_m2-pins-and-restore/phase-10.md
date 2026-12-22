---
n: 10
title: "Doctor reports the executable each installed command resolves to"
status: "✅"
result: false
---
# Phase 10: `parinn doctor` checks the installed commands

Requirements. ADM-17: `parinn doctor` reports the executable each
installed hook and MCP server command resolves to and fails when it is not
the installed one. Invariant I2 holds it.

Design. `doctor` reads the registrations in the user settings, the
managed settings and the `managed-mcp.json` beside them, and each
installed ParleyInn plugin that no settings file turns off. A command
resolves as a path, with the plugin's root variable put in, else on the
`PATH` `doctor` runs with; the plugin's launcher resolves to the
executable it starts on this platform. The installed executable is the
one `doctor` runs as, or a copy with its bytes. `doctor` never prints a
command's words. A file it cannot read fails it. It starts no command and
writes nothing (I4, ADM-10). It also shows each file name it prints with
no character a terminal acts on.

Not here. A repository's own settings, which ParleyInn never installs
into.

BDD coverage decision: `@ADM-17` drops `@pending`, all three rows bound.
Its plugin row lists the built plugin in `installed_plugins.json` as
Claude Code 2.1.355 does.

RED. Unit tests of `doctor` fail: it says nothing of an installed command.

GREEN. The reading, resolving and comparing, and the scenario's steps.

Gate. `@ADM-17` passes under cucumber; fmt, clippy and `mdsmith check .`
pass.
