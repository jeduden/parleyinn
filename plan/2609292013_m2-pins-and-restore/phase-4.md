---
n: 4
title: "A configuration pin restores once accepted"
status: "✅"
result: false
---
# Phase 4: a pin declared in the principal's configuration restores

Requirements. PIN-01's last row runs: the principal's configuration declares
a pin and a widening principal act recorded its digest, so the qualifying
pin count is 1. ADM-04 holds the rule: a settings change that adds a pin
applies only once the widening act that accepts the configuration records
its digest, and each pin it adds is recorded as its device seat's pin act,
so active pins derive from the record (I10).

BDD coverage decision: `@PIN-01`'s last row joins the `@runs` block and
the scenario drops `@pending`. The steps bind in
`tooling/scenario/tests/bdd/pins.rs`. No `@S<n>` scenario applies.

Design. The principal's configuration declares a configuration pin
under the settings keys `configuration_pin.<slot>.text`,
`configuration_pin.<slot>.type` and `configuration_pin.<slot>.priority`,
where `<slot>` is a slot the configuration chooses for it. Each such
key adds a pin, so it waits for acceptance (ADM-04). A configuration pin
belongs to the personal room, as every pin the node adds does until joins
give a seat elsewhere. Repository configuration never adds one
(SEC-11): its `configuration_pin.*` keys are ignored, audited and
counted. Accepting the configuration records the digest act, then one
pin act per declared slot whose text no pin of the personal room holds
yet, through the same checks `parinn pin add` makes.

This phase only adds. Editing a configuration pin (a new pin version) and
unpinning one that the configuration no longer declares wait for the pin
versions and the unpin of PIN-04; until then such a change stands as it
stood, and the acceptance says so for each pin it holds already.

RED. Bind the last row. It fails today: `configuration_pin.*` is no
settings key, so the configuration fails validation naming the key.

GREEN. Add the `configuration_pin.<slot>` keys to the settings schema
in the configuration crate, give them an acceptance kind of adding a
pin, and have the acceptance in the core record the pin acts. `<slot>`
lands in `docs/domain-model/pins-and-context.md` and the settings-key
rule of its hub with the keys.

Gate. `@PIN-01` passes under cucumber with no row pending; fmt, clippy,
the coverage floors and `mdsmith check .` pass.
