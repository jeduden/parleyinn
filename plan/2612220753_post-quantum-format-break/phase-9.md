---
n: 9
title: "Result receipts are hybrid"
status: "🔲"
result: false
---
# Phase 9: result receipts are hybrid

Requirements. PRV-19's clauses on result receipts and the key list, on
ENG-42 and ENG-44. `@PRV-19` stays `@pending`.

BDD coverage decision: the result receipt scenarios keep passing with
hybrid keys.

RED. `parinn result-receipt check` refuses a receipt with one signature
of the two, and a bare hex line in the key list.

GREEN. Sign receipts with both halves. Key-list lines carry both public
keys, tagged. Rewrite `.github/result-receipt-keys.txt` and the
action's input description. CODEOWNERS names the list, so ask the
stakeholder once.

Gate. The `result-receipt` scenarios pass.
