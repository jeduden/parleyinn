---
summary: >-
  How to install ParleyInn through the harness's managed settings or a
  runner image, since `parinn install` never writes managed settings
  (ADM-03).
---
# Managed install

`parinn install` changes the harness's user settings only. While the
harness's managed settings are in force it writes nothing and exits 1,
naming this page.

To install through the managed settings, an administrator adds the same
registrations `parinn install` would show:

- each hook of the hook contract, in the harness's managed settings, as the
  command `parinn hook <hook>`, with the tool hooks matching `Bash`;
- the MCP server, in the `managed-mcp.json` beside them, as the command
  `parinn` with the argument `mcp`.

The commands name `parinn` on `PATH`, so the runner image must put the
core executable there. They carry no path, secret or record content
(ADM-17). Each names `parinn` and a hook, or `mcp`. A test holds this (test:
`the_registered_commands_spell_no_path_and_no_argument_but_a_name`).

The principal then runs `parinn doctor`. It reports the executable each of
these commands resolves to on the `PATH` it runs with. It exits 1 when one is
not the executable `doctor` itself runs as (ADM-17).

ParleyInn's first start through those hook handlers creates the node's
personal room as its device seat's first act (ADM-02).
