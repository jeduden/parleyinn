---
summary: >-
  Harness session observations survive a locked store.
---
# Harness session observations survive a locked store

- A harness session's start and end observations are no longer lost when
  another process keeps the store locked past the hook budget: each is
  held beside the store with no hook order, so it orders nothing, and is
  counted and audited under `hook_order_not_taken`. While one waits to be
  taken into the store, `parinn result-receipt make` signs every result
  `unbound`. A hook handler takes them in for at most half of what is
  left of its hook budget; the rest wait for a later opener.
