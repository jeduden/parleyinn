---
summary: >-
  A quarantined pin version no longer restores, and a quarantine that removes
  one from a restore block is a widening act.
---
# Quarantined pins

- A quarantined pin version no longer restores. The pin restores by its newest
  version that no quarantine excludes, or not at all, until the quarantine is
  released (SEC-12, PIN-10). Before this release `parinn quarantine add` said
  that a pin was quarantined, and later restore blocks still held its text.
- `parinn quarantine add` is a widening act when it removes a pin version from
  a restore block. It then needs the risk acceptance while a run leaves
  residual risks open (OWN-22), and a refusal names the pin versions it would
  remove. Any other quarantine stays a cut act, and a pin version recorded
  after a cut one restores until a widening one.
- `parinn quarantine add` and `release` say of each pin they hold by which
  version it restores now, with the address of that version, or that it no
  longer restores.
- `parinn pin list` names the version a pin qualifies by when that is not its
  newest, and `--json` gives it as `restoring_version`. It shows no quarantined
  text: `--json` holds null in its place.
- Upgrade note: a quarantine recorded by an earlier build is a cut act, so the
  pins it holds still restore. Run `parinn quarantine add` with its selector
  again to take them out of the restore blocks.
