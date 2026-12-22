---
n: 6
title: "The hybrid requirements are in the SRS"
status: "🔲"
result: false
---
# Phase 6: the hybrid requirements are in the SRS

Requirements. PRV-11, PRV-12, ENG-42 and ENG-44 changed, each scenario
with them. No code.

BDD coverage decision: new steps stay `@pending`. A changed scenario
that passes today, `@PRV-11`, keeps its passing steps bound.

Write, from the rulings of 6 and 8 December 2026:

- A device key is a composite of Ed25519 and ML-DSA-87. Its seat
  certificates and key events carry both signatures.
- A node refuses one that lacks either, counted and audited. There is
  no policy that accepts classical ones.
- A result receipt and its key-list line are hybrid too.
- A seat key stays Ed25519 for short-term seals. Its countersignature
  proves possession only; trust rests on the device key's two
  signatures. Its long-term key arrives with seals (REC-30).
- SECURITY.md says release signing is classical until Sigstore ships
  post-quantum signatures.

This changes PRV-11 and PRV-12, so ENG-29 asks for an ADR with a named
human security reviewer. Ask the stakeholder once. Consult the domain
model agent.

Gate. The scenario gate and `mdsmith check .` pass.
