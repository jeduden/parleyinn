---
n: 5
title: "Certificates and key events are signed as MessagePack"
status: "🔲"
result: false
---
# Phase 5: certificates and key events are signed as MessagePack

Requirements. PRV-11 and PRV-12, unchanged in text: only the bytes under
their signatures and digests change. No scenario leaves `@pending`.

BDD coverage decision: `@PRV-11` keeps passing.

RED. A signature over the JSON encoding of a certificate is refused,
counted and audited.

GREEN. Sign the label, the kind and the body's MessagePack bytes. Take
certificate and key event digests over the same bytes. Store both as
those bytes. Regenerate the golden home.

The diff touches the signing code of an I2 requirement. Ask the security
review whether ENG-29 applies before the pull request opens.

Gate. `@PRV-11`, `@SEC-22` and the golden home tests pass.
