---
summary: >-
  Ingest asks the store once for all the events a transcript line names.
---
# Ingest asks once for the events a line names

- Ingest reads a transcript line that holds recall results faster: it asks
  the store once for all the events the line names, and nothing for a line
  over 8 MiB that holds no envelope.
