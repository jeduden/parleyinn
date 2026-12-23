---
summary: >-
  Configuration acceptance keeps an unpin or edit of a configuration pin.
---
# Configuration acceptance keeps an unpin or edit

- `parinn configuration accept` no longer adds a configuration pin's
  declared text again after `parinn pin edit` or `parinn pin unpin`, as
  long as the last acceptance declared that text under the same slot and
  the last pin added with it has the declared pin type and pin priority
  (PIN-01).
