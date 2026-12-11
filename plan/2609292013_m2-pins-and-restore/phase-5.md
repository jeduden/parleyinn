---
n: 5
title: "Install shows its diff and never writes managed settings"
status: "🔲"
result: false
---
# Phase 5: `parinn install` shows its diff and never writes managed settings

Requirements. ADM-02's install half: `parinn install` displays a diff of
every harness configuration change and needs confirmation or `--yes`, and a
declined install leaves the settings file unchanged. ADM-03: the harness's
managed settings are detected and never written; with them in force the
command exits 1, names the documented managed install path and leaves the
file byte-identical. ADM-17: the hook and MCP commands install registers
carry no secret, no record content and no path under the OS user's home,
naming the core executable through the plugin's root variable, else on
`PATH`. Invariant I7 holds ADM-02 and ADM-03; I2 holds ADM-17.

Later phases take the rest. ADM-02's uninstall half needs the terminal and
the act that turns capture off. ADM-01 is the plugin bundle. ADM-10 is
doctor and `--fix`. The personal room's create act at first
start already holds from the node's genesis (`administration::node`); this
phase binds `@ADM-03`'s first steps to it and adds none.

BDD coverage decision: `@ADM-03` and the `parinn install --yes` row of
`@ADM-17` drop `@pending` and bind in
`tooling/scenario/tests/bdd/administration.rs`. `@ADM-02` stays `@pending`
until its uninstall half lands; its install steps are bound here and
reused. No `@S<n>` scenario applies.

Design. `install` is a new core verb. It builds the registrations of the
hook contract and of `parinn mcp` as one JSON patch over the harness's
user-scope settings file, renders it as a diff, and writes only after
`--yes` or a confirmation read from a terminal. It first looks for the
managed settings file; if it exists, install writes nothing and exits 1.
Commands name `parinn` on `PATH`, never an absolute path, and carry no
arguments but the hook name. The patch records what it added, so a later
uninstall reverses exactly that. Install adds the registrations and
nothing else (I7); it audits each refusal and each write (I6).

RED. Bind `@ADM-03`: it fails today because `install` is no verb.

GREEN. Add the verb and the diff renderer in the core, the managed
settings probe behind a path the test world points at a temporary file,
and the registration builder. The core stays at B0: it reads and writes
files only (I4).

Gate. `@ADM-03` and the bound rows of `@ADM-17` pass under cucumber; fmt,
clippy, the coverage floors and `mdsmith check .` pass.
