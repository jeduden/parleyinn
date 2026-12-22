---
n: 5
title: "ML-DSA-87 is linked into the core"
status: "🔲"
result: false
---
# Phase 5: ML-DSA-87 is linked into the core

Requirements. ENG-18 and ENG-26 for one new dependency. No scenario
changes state.

BDD coverage decision: the ENG-18 scenario and the reach test. Unit
tests hold ML-DSA-87 to published FIPS 204 vectors.

RED. A unit test signs and verifies with an ML-DSA-87 key kept as its
seed, and refuses an altered message and an altered signature.

GREEN. Add ADR-2612081000, "ML-DSA-87 through the `ml-dsa` crate",
from the project files (`pq-migration/pending/`), and mark it accepted.
Take `ml-dsa` 0.1.3 or newer and check its advisories again. List its
tree in the reach test. Run the `unsafe` scan the ADR asks for. Add the
license texts. Record in the Handoff the sign and verify times, the peak
stack in a debug build, and the growth of the executable.

CODEOWNERS names the manifests, so ask the stakeholder once. If the
crate fails a check, `libcrux-ml-dsa` is the ADR's fallback.

Gate. The reach test, `cargo deny` and the ENG-18 scenario pass.
