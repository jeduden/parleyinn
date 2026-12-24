---
summary: >-
  Quarantining a pin version keeps it out of restore blocks, and a quarantine
  that removes one from a restore block is a widening act.
---
# Quarantined pins

- Quarantining a pin version now keeps it out of restore blocks. The pin
  restores by its newest version that no quarantine excludes, or not at all,
  until the quarantine is released (SEC-12, PIN-10). Before this release
  `parinn quarantine add` said that a pin was quarantined, and later restore
  blocks still held its text.
- `parinn quarantine add` is a widening act when it removes a pin version from
  a restore block. It then needs the risk acceptance while a run leaves
  residual risks open (OWN-22), and a refusal names the pin versions it would
  remove. Any other quarantine stays a cut act. A pin version recorded after a
  cut quarantine restores until a widening one covers it.
- `parinn quarantine add` and `release` say, for each pin they cover of a type
  that restores, by which version it restores now and at which address, or
  that it does not restore.
- `parinn pin add`, `pin edit`, `intent set` and `configuration accept` say
  when a quarantine in force keeps the version they record from restoring.
- At a terminal, `parinn pin list` names the version a pin restores by when
  that is not its newest, and `--json` gives it as `restoring_version`. It
  shows no quarantined text: `--json` holds null in its place.
- After two or more node identity changes, quarantines and releases count in
  the order they were recorded. Before this release a released quarantine
  could stay in force, and one added again could be missing, in recall too.
- Upgrade note: a quarantine recorded by an earlier build is a cut act, so the
  pins it covers still restore. Run `parinn quarantine add` with its selector
  again to take them out of the restore blocks.
