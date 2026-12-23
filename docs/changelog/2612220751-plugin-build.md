---
summary: >-
  A script builds the Claude Code plugin.
---
# A script builds the Claude Code plugin

- `plugin/build.sh` builds the Claude Code plugin from a release build's
  executables: it registers the seven hooks, each with its timeout, and
  the MCP server, and starts the executable of the platform it runs on
  (ADM-01). No release publishes it yet.
