---
n: 3
title: "Event content is committed and stored as MessagePack"
status: "🔲"
result: false
---
# Phase 3: event content is committed and stored as MessagePack

Requirements. REC-17 and REC-09 in the new encoding. No scenario leaves
`@pending`.

BDD coverage decision: `@REC-09` and `@REC-17` keep passing where they
pass today.

RED. A commitment opens only to the content's MessagePack bytes. A store
of the JSON encoding is refused with a counted, audited error that says
to regenerate it.

GREEN. Commit to the MessagePack bytes. Store `content` as a blob and
payload files in the same bytes. Readers decode strictly: recall, purge,
rebuild and the search index. The payload threshold counts the new
bytes. A string or byte field of content that takes the encoding past
64 MiB is written, hashed, checked and read in parts, never refused
(§8.3). Keep the columns SQL reads today, and the search text, readable
with `sqlite3`. Record the encoding in `meta`. Regenerate the golden
home. Record in the Handoff the store size and the append time before
and after.

Gate. The workspace tests, `@REC-09`, `@REC-17` and the golden home
tests pass.
