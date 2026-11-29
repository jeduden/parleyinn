---
n: 11
title: "Token keys sign a result receipt"
status: "🔲"
result: false
---
# Phase 11: token keys sign a result receipt

Added on 29 November 2026. The first key list holds one container's
device key, which changes per container, so each receipt from a new
cloud node would need a pull request to a path `CODEOWNERS` names.
Taken before phase 7, which cannot decide anything on that list.

Goal. An ephemeral node signs with the token key its access token
carries, and the receipt holds the token certificate (SEC-10). The
default branch lists device keys, never one key per node, and `check`
accepts a token key only through a certificate chain to a listed key.

Depends on phase 10 for the signed format.

Model. Opus, high effort: key and certificate handling on a small
surface.

Risk. Security-sensitive. It changes what
`.github/result-receipt-keys.txt` and the Result receipt workflow hold,
both paths `CODEOWNERS` names, so it waits for the stakeholder's consent
comment.

Gate. A receipt signed by a token key of a fresh container verifies
against the unchanged list; an expired, revoked or uncertified token key
is refused.
