#!/bin/bash
# Fetches the token-usage report the previous review of the pull request
# kept, for `review-run usage --previous`. It only fetches, and only
# from main's review workflow's artifacts: `review-run previous select
# --of usage` decides which artifact is trusted by the rule the previous
# findings are picked by. Best effort: whatever it cannot list, look up
# or read, it says in the job's summary and in a warning and goes on with
# no comparison, and it never fails the review (I6, I9). It also leaves
# the reason in $RUNNER_TEMP/previous-usage/missing.txt, which
# scripts/review-usage.sh hands `review-run usage` as --previous-missing,
# so the page carries a counted note of it (ENG-46). Each call to
# api.github.com has a deadline (ENG-03).
#
# Run by scripts/review-usage.sh, which has the values the workflow hands
# it in the environment; it takes the shell's default, no pipefail.
# Prints the file's path, nothing when no earlier report qualifies.
set +e

dir="$RUNNER_TEMP/previous-usage"
mkdir -p "$dir"
rm -f "$dir/missing.txt"
file=""
missing=""
lookups_failed=0
note="No earlier usage report of this pull request was found, so the report compares nothing."

fetch() {
  timeout 120 gh api --paginate "repos/$REPO/actions/artifacts?name=review-usage-$PULL&per_page=100" \
    --jq '.artifacts[]' > "$dir/pages.json" || return 1
  jq -s '{artifacts: .}' "$dir/pages.json" > "$dir/artifacts.json" || return 1
  : > "$dir/runs.ndjson"
  for id in $(jq -r '[.artifacts[].workflow_run.id | select(. != null)] | unique | .[]' \
    "$dir/artifacts.json"); do
    if ! timeout 60 gh api "repos/$REPO/actions/runs/$id" --jq '{id, path, event}' \
      >> "$dir/runs.ndjson"; then
      lookups_failed=$((lookups_failed + 1))
      echo "::warning::the look-up of run $id on api.github.com failed or timed out, so its usage report is not considered" >&2
    fi
  done
  jq -s . "$dir/runs.ndjson" > "$dir/runs.json" || return 1
  picked=$(timeout 600 cargo run --locked --quiet --offline -p review-run -- previous select --of usage \
    --pull "$PULL" --artifacts "$dir/artifacts.json" --runs "$dir/runs.json") || return 1
  id=$(sed -n 's/^previous_artifact=//p' <<< "$picked")
  [ -n "$id" ] || return 0
  # One byte past the 16 MiB `review-run usage` reads, so a file past it
  # is refused and never cut short into one that reads.
  timeout 120 gh api "repos/$REPO/actions/artifacts/$id/zip" > "$dir/usage.zip" || return 1
  unzip -p "$dir/usage.zip" usage.json | head -c 16777217 > "$dir/usage.json" || return 1
  [ -s "$dir/usage.json" ] || return 1
  file="$dir/usage.json"
  note="Earlier usage report: artifact $id."
}

if ! fetch; then
  file=""
  missing="usage report of the earlier review could not be listed, looked up or read from api.github.com, so the report compares nothing"
  note="The $missing."
  echo "::warning::$note" >&2
elif [ "$lookups_failed" -gt 0 ]; then
  missing="$lookups_failed run look-ups on api.github.com failed or timed out, so the usage reports of those runs were not considered"
  note="$missing."
fi
[ -z "$missing" ] || echo "$missing" > "$dir/missing.txt"

echo "::notice::$note" >&2
echo "$note" >> "$GITHUB_STEP_SUMMARY"
echo "$file"
exit 0
