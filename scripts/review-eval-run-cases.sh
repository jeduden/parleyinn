#!/bin/bash
# Runs the cases of each reviewer component the pull request changes,
# failing on the evaluation harness's own failure or a leaked token, and
# leaves the plan beside the findings once every case is decided (ENG-32).
#
# Run by .github/workflows/review.yml, which hands it its values in
# the environment; it takes the shell's default, no pipefail.
set -e

mkdir -p review-eval
printf '%s' "$EVAL_PLAN" > eval-plan.json
set +e
cargo run --locked --quiet -p review-eval -- run --checkout . --tree pr-head \
  --cases pr-head/tooling/review-eval/cases --base-cases tooling/review-eval/cases \
  --plan eval-plan.json --out review-eval --parallel 12 \
  --credential "$RUNNER_TEMP/claude-credential"
code=$?
set -e
if [ "$code" -eq 3 ]; then
  echo "::error::an agent's output in the reviewer evaluation held the Claude Code OAuth token, now redacted; revoke and rotate it"
  exit 3
fi
# Exit 1 is a failed case, or an evaluation harness that stopped before it
# wrote its findings.
if [ "$code" -gt 1 ] || [ ! -e review-eval/findings.json ]; then
  echo "::error::the reviewer evaluation did not run to its end (exit $code)"
  exit 1
fi
# Every case is decided, so a later review of this head may keep this
# evaluation under an equal plan (scripts/review-eval-read-plan.sh).
cp eval-plan.json review-eval/plan.json
