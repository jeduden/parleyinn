#!/bin/bash
# Writes the review's token-usage report, review/usage/report.html and
# review/usage/usage.json, from the run logs `review-run` kept, with the
# previous review's usage.json beside it when one was fetched. It only
# reports and never fails the review: a report that could not be written
# is a warning in the log and a line in the job summary (I6, I9).
#
# Run by .github/workflows/review.yml, which hands it its values in
# the environment, before the scrub step that covers review/usage; it
# takes the shell's default, no pipefail.
set +e

# The previous review's report, best effort and only from main's review
# workflow's artifacts; it prints its path, or nothing.
PREVIOUS_USAGE=$(scripts/review-previous-usage.sh)
# Why it could not fetch one, when it could not: a counted note on the
# page, and not only a line in the job's log (ENG-46, I6).
PREVIOUS_MISSING=$(cat "$RUNNER_TEMP/previous-usage/missing.txt" 2>/dev/null)
if cargo run --locked --quiet --offline -p review-run -- usage --workdir . --out review/usage \
  --spent-before "${SPENT:-0}" ${PREVIOUS_USAGE:+--previous "$PREVIOUS_USAGE"} \
  ${PREVIOUS_MISSING:+--previous-missing "$PREVIOUS_MISSING"}; then
  echo "The token-usage report, report.html, and its data, usage.json, are in the review-usage-$PULL artifact." >> "$GITHUB_STEP_SUMMARY"
else
  echo "::warning::the review's token-usage report could not be written; the review is unaffected"
  echo "The review's token-usage report could not be written (counted: 1); the review is unaffected." >> "$GITHUB_STEP_SUMMARY"
fi
exit 0
