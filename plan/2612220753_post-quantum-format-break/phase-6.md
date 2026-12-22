---
n: 6
title: "The hybrid requirements are in the SRS"
status: "🔳"
result: false
---
# Phase 6: the hybrid requirements are in the SRS

Requirements. PRV-19, new, and REC-30 changed. Pull request #286 carries
this phase. It waits for the named security reviewer's approval under
ENG-29, on ADR-2612220800. No thread of its own starts for it.

PRV-19 says it all, so PRV-11, PRV-12, ENG-42 and ENG-44 keep their
text and `@PRV-11` stays bound. Two points bind later phases:

- A seat key that signs anything but a short-term seal or its own
  countersignature is a composite. That includes room acts.
- A composite seat key's seat certificate covers both public keys
  (REC-30).

The phase closes when #286 merges.
