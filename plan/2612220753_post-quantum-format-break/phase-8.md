---
n: 8
title: "Device keys, certificates and key events are hybrid"
status: "🔲"
result: false
---
# Phase 8: device keys, certificates and key events are hybrid

Requirements. PRV-19 for device keys, seat certificates and key events,
on PRV-11 and PRV-12. `@PRV-19` stays `@pending`: room acts and
long-term seals do not exist yet.

Seat keys stay Ed25519 here, since none signs a room act or a long-term
seal yet. The phase that ships either mints the composite seat key and
puts both public keys in its certificate.

Start after phase 5 of plan 2612220757, so certificates and key events
are signed over their MessagePack bytes.

BDD coverage decision: `@PRV-11` passes with its new steps.

RED. A seat certificate or key event with one signature of the two is
refused, counted and audited.

GREEN. The device key is minted, kept and fetched as a composite. It
signs certificates and key events twice over the same bytes. A node
identity change mints a composite too. No hook handler may exceed its
budget: measure verification on the hook path (I9). Regenerate the
golden home.

Gate. `@PRV-11` and the golden home tests pass; the measurement is in
the Handoff.
