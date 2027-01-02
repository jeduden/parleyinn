---
id: ADR-2701021353
title: "A structural field holds up to 160 characters"
status: accepted
summary: >-
  ENG-29's record of a change to LMK-03: a structural field is kept up to 160
  characters, no longer 80, so that a landmark shows the file paths of an agent
  worktree. The allow-listed character set stays as it is.
---
# ADR-2701021353: a structural field holds up to 160 characters

Accepted on 2 January 2027 by Jan-Eric (GitHub `jeduden`), the named
security reviewer. Shown that LMK-03's text changes from "a maximum length
(default 80†)" to "a maximum length (default 160)", they were asked "Raise the
longest file path a landmark shows to 160 characters?" and chose "Raise to
160" over 120 and 80.

## Context

LMK-03 keeps a file path, tool name, MCP server name or branch name only when
it holds allow-listed characters alone and is no longer than a limit. Any other
value shows as `<field:HASH8>`. The limit, 80, was a first guess that M3 had to
settle; spike S8 had already seen an 85-character path in a real run.

Harness file tools name files by absolute path. Of this repository's 3,653
files, this share keeps its path:

| Checkout                                  | 80  | 120 | 160      |
| ----------------------------------------- | --- | --- | -------- |
| A cloud checkout                          | 69% | 99% | over 99% |
| Under a home directory                    | 45% | 97% | over 99% |
| An agent worktree, its path 77 characters | 0%  | 43% | 96%      |

The worktree's path is made up as a typical one. A landmark full of hashes
tells an agent nothing of what it did.

## Decision

LMK-03's default maximum length is 160 characters, and no longer a target of
§12.3. The character set, and the hash in place of any other value, stay.

## Alternatives

- **120.** Enough for a plain checkout, but more than half of a worktree's paths
  stay hashes.
- **80.** The least text a hostile file name can put before an agent, and no
  path of a worktree is shown.

## Consequences

- A hostile file name can put 80 more characters before an agent. They hold no
  space, quote or angle bracket, so they can neither close an envelope nor form
  a restore delimiter, but they can spell words.
- The limit is the same for tool, MCP server and branch names.
- A landmark's lists keep LMK-02's own caps, 16 names and 800 characters, so a
  landmark grows no longer than before.
