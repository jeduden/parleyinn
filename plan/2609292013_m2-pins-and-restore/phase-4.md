---
n: 4
title: "A pin declared in the person's configuration restores once accepted"
status: "🔲"
result: false
---
# Phase 4: a pin declared in the person's configuration restores

Requirements. PIN-01's last row runs: the person's configuration declares
a pin and a widening principal act recorded its digest, so the qualifying
pin count is 1. ADM-04 holds the rule: a settings change that adds a pin
applies only once the widening act that accepts the configuration records
its digest, and each pin it adds is recorded as its device seat's pin act,
so active pins derive from the record (I10).

BDD coverage decision: `@PIN-01`'s last row joins the `@runs` block and
the scenario drops `@pending`. The steps bind in
`tooling/scenario/tests/bdd/pins.rs`. No `@S<n>` scenario applies.

Design. A configuration declares a pin under the settings key
`pin.<name>`, with the settings `text`, `type` and `priority`. Each such
key widens, so it waits for acceptance (ADM-04). A repository
configuration never adds one (SEC-11): its `pin.*` keys are ignored,
audited and counted. `parinn configuration accept` records the digest
act, then one `pin_add` act per declared pin whose text is new, through
the same checks `parinn pin add` makes (bounds, delimiters, secrets).
A pin the configuration no longer declares stays: removing one is a cut
that `parinn pin` takes, never a side effect of a settings change.

RED. Bind the last row. It fails today: `pin.*` is no settings key, so
the configuration fails validation naming the key.

GREEN. Add the `pin.<name>` keys to the settings schema in the
configuration crate, mark them widening, and have the acceptance in the
core record the pin acts. Consult the domain-model agent on the key
names before they land.

Gate. `@PIN-01` passes under cucumber with no row pending; fmt, clippy,
the coverage floors and `mdsmith check .` pass.
