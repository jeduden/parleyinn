---
summary: >-
  Hooks stay fast on a node that recorded many runs.
---
# Hooks stay fast on a node that recorded many runs

- The hook handlers no longer decode the seat certificate of every recorded
  run. On a home with 2,000 runs, `SessionStart` and `UserPromptSubmit`
  take about half the time they did, well within their hook budgets
  (NFR-01, NFR-02).
