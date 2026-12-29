---
summary: >-
  Hooks stay fast on a node that recorded many runs.
---
# Hooks stay fast on a node that recorded many runs

- The hook handlers no longer decode the seat certificate of every recorded
  run. Over the benchmark suite's home of 300 runs, `SessionStart` went from
  a median of 17.1 ms to 11.5 ms and `UserPromptSubmit` from 10.9 ms to
  8.2 ms (NFR-01, NFR-02).
