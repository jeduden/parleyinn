---
summary: >-
  `parinn backup restore` shows what a backup holds that this node lacks, and
  reinstates it on `--yes`.
---
# Backup restore

- `parinn backup restore DIR` checks the copy in `DIR` as `parinn verify` does,
  its audit log too, and shows what it would reinstate, each segment it would
  refuse and each pin that will not restore. It reinstates and records nothing
  without `--yes`, and such a preview exits 0 unless the whole is refused.
  `--json` prints the same as JSON (ADM-06 in part).
- With `--yes`, a widening principal act, it reinstates every other event this
  node lacks, or none if the home would not pass `parinn verify` with them.
  They count as received and stay untrusted for agents here (I8), and no
  principal act among them takes effect here.
  To recall them at a terminal, name the room the command prints, as in
  `parinn event search WORDS --room ID`.
- A run it reinstates leaves the residual risks open here, as a run of this node
  does. Where none was open before, record a risk acceptance before the next
  widening act, another backup restore and its preview included:
  `parinn risk-acceptance record` (OWN-22).
- It refuses the whole copy where a quarantine, a purge, a seat certificate, a
  room, a cited event or the search index of the copy and of this node do not
  fit together. It names, audits and counts each cause and records none.
- It refuses a segment, and every later one of that writer, where the segment
  claims a writer of this node or holds a second event at one seq. With `--yes`,
  and where the rest is not refused whole, it records each, audits and counts
  it, and exits 3. To recall what such a segment holds, make the backup restore
  in a new home.
- The audit log names the copy before anything is reinstated, and nothing is
  when it takes no entry. It notes the act once it is recorded. Where it takes
  no note, the act stands, the command names it and fails, and the entry stays
  owed for the next command that writes such entries (OPS-07).
- `parinn purge` lists the copy a backup restore started from beside the
  backups, as it erases nothing there (SEC-31). It shows a path with nothing a
  terminal would act on (SEC-06).
- While it runs, the home takes no other write: other `parinn` processes wait
  for theirs, or fail it.
- On a home set back to an earlier state, make the backup restore in a new home
  instead, as the preview says. The first `--yes` on the old one records its
  refusals where the copy may hold other events, so a second `--yes` can find a
  second event at one seq, and `parinn verify` reports `refused` from then on.
- Reinstated events do not age under a retention policy. A new home that
  ingests the same transcripts records their lines again.
- An audit entry the copy still owes its own audit log is lost: it is in neither
  that log nor this node's, so its act has no entry (OPS-07).
