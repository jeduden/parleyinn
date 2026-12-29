---
summary: >-
  What a replaced CI run left cancelled no longer holds a pull request back.
---
# Checks of a replaced CI run

- The review gate and `scripts/pr-blockers.sh` leave out the checks a CI run
  had cancelled once a newer CI run on the same commit has its `CI` check
  (ENG-28). Before, a matrix job cancelled before it expanded made the gate
  request changes on a commit that passed.
- `scripts/pr-blockers.sh` counts only the newest run of each check, and names
  a head with no `CI` result as blocked.
