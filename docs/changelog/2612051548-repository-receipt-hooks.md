---
summary: >-
  The repository installs the receipt hooks.
---
# The repository installs the receipt hooks

- This repository installs the receipt hooks: `.claude/settings.json`
  runs `parinn hook` for `SessionStart`, `PreToolUse`, `PostToolUse`,
  `PostToolUseFailure` (matched to `Bash`) and `SessionEnd`, and
  `.mcp.json` registers `parinn mcp`, each only when `parinn` is on
  `PATH` and outside CI. `mise.lock` locks `parinn` v0.2.0, which the
  Result receipt workflow downloads. docs/ci.md says how an
  agent makes a receipt and re-runs a check `make` names unbound
  (REC-29). REC-27 to REC-29 and ASM-23 to ASM-25 keep their scenarios
  `@pending` until they are written.
