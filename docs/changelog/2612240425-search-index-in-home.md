---
summary: >-
  The search index stays in a home whose path is not UTF-8.
---
# The search index stays in the home

- In a home whose path is not UTF-8, the search index now lies in the home
  beside `store.db`, as in any other home (SEC-02). Before this release each
  command, hook handler and MCP server that wrote to the store put a
  `search_index` in its own working directory, and a purge erased only from
  the one where it ran. Upgrade note: if your home has such a path, look in
  each directory you ran `parinn` or a harness in, and delete
  `search_index`, `search_index-wal` and `search_index-shm` there. They hold
  the words of recorded events. Nothing is lost: the home derives its own
  index again from the record.
