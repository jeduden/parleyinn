---
n: 6
title: "Stable ids: every id resolves and `trace` prints its links"
status: "✅"
result: true
summary: >-
  Every requirement and ADR id named outside plan/ and research/ now
  resolves or is listed with its reason, and `trace` prints one
  requirement's scenario, steps, ADRs and plans. ENG-27 holds the gate.
---
# Phase 6 result

## Handoff

- No requirement was added and no scenario changed its `@pending` tag.
- ENG-27: the id gate has its drift case.
- Five ids are named with no definition, each listed with its reason in
  `tooling/engineering/unresolved-ids.txt`: four retired or withdrawn
  requirements and one ADR draft from a closed pull request.
- `plan/` and `research/` are not read, so the plan's criterion "no
  Markdown file names an id that does not resolve" holds outside them.
- `trace` reads decisions from `docs/adr/` only. A decision still
  written as a bullet in SRS §4.5 shows once phase 3 gives it a file.
- Phase 9 can feed reviewers the `trace` output.
