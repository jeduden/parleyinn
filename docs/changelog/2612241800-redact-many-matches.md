---
summary: >-
  Redacting a text with very many matches takes far less memory.
---
# Many matches in one text

- Redaction no longer holds every match of a text it holds whole (SEC-05). A
  string of 6 MiB that a pattern in `redaction.extra_patterns` matches at every
  character took about 640 MiB, and takes about 180 MiB, of which 156 MiB is
  the redacted text. What is redacted stays the same.
