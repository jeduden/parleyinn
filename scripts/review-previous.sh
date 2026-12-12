#!/bin/bash
# Fetches the findings the previous review of the pull request kept, for
# `review-run --previous` (ENG-37). It only fetches: `review-run previous
# select` decides which artifact is trusted, since an artifact of this
# name may come from any workflow a pull request defines, and `review-run
# previous check` refuses a file that does not read. Whatever it finds or
# lacks, it says in the job's summary and goes on, a listing, a pick or
# a file that fails included: a review with no history counts every
# finding new, and says so (I6).
#
# It fetches the previous review's round record, and each generalist's
# answer on that head, from the same artifact (ENG-47) and says, by git, whether the round's head is an ancestor of
# this review's head or equal to it; `review-run` decides the round from
# the two. A record the artifact lacks is said in the job's summary and
# makes no round: a full round; one that lacks the answers makes every
# generalist run normally. One cut at the cap is handed on and
# refused by `review-run` with a progress line, which makes a full round.
#
# Run by .github/workflows/review.yml, which hands it its values in
# the environment; it takes the shell's default, no pipefail. Writes
# `file` to the step's outputs, empty when no earlier findings qualify,
# and `round_args`, the flags that hand `review-run` the round record,
# empty when there is none.
set -e

dir="$RUNNER_TEMP/previous"
mkdir -p "$dir"
file=""
round_args=""

note="No earlier review of this pull request was found, so every finding is new."
skipped=0
if ! gh api --paginate "repos/$REPO/actions/artifacts?name=review-findings-pr-$PULL&per_page=100" \
  --jq '.artifacts[]' > "$dir/pages.json" \
  || ! jq -s '{artifacts: .}' "$dir/pages.json" > "$dir/artifacts.json"; then
  note="The artifacts of earlier reviews could not be listed, so every finding is new."
else
  for id in $(jq -r '[.artifacts[].workflow_run.id | select(. != null)] | unique | .[]' \
    "$dir/artifacts.json"); do
    gh api "repos/$REPO/actions/runs/$id" --jq '{id, path, event}' \
      || echo "::warning::run $id of an earlier review's findings could not be read; its artifact is refused" >&2
  done | jq -s . > "$dir/runs.json"
  if picked=$(cargo run --locked --quiet --offline -p review-run -- previous select \
    --pull "$PULL" --artifacts "$dir/artifacts.json" --runs "$dir/runs.json"); then
    id=$(sed -n 's/^previous_artifact=//p' <<< "$picked")
    skipped=$(sed -n 's/^previous_skipped=//p' <<< "$picked")
    if [ -n "$id" ]; then
      # The cap is one byte past what `previous check` accepts, so a file
      # past it is refused and not cut short into one that reads.
      if gh api "repos/$REPO/actions/artifacts/$id/zip" > "$dir/findings.zip" \
        && unzip -p "$dir/findings.zip" findings.json | head -c 1048577 > "$dir/findings.json" \
        && cargo run --locked --quiet --offline -p review-run -- previous check "$dir/findings.json"; then
        file="$dir/findings.json"
        note="Earlier review: the findings of artifact $id."
        # One byte past the cap `review-run` reads, so a record past it is refused.
        unzip -p "$dir/findings.zip" round.json 2> /dev/null | head -c "$((0x100000 + 1))" > "$dir/round.json"
        if [ -s "$dir/round.json" ]; then
          ancestor=no
          prev=$(jq -r '.head // empty' "$dir/round.json" 2> /dev/null || true)
          if [ -n "$prev" ] && git -C pr-head merge-base --is-ancestor "$prev" "$HEAD_SHA" 2> /dev/null; then
            ancestor=yes
          fi
          round_args="--round=$dir/round.json --round-ancestor=$ancestor"
          # The generalists' answers (ENG-47), from the same artifact: one byte past the cap
          # `review-run` reads, so a record past it is refused. An artifact that lacks them says
          # so, and every generalist runs normally, counted by `review-run`.
          unzip -p "$dir/findings.zip" generalists.json 2> /dev/null | head -c "$((0x400000 + 1))" > "$dir/generalists.json"
          if [ -s "$dir/generalists.json" ]; then
            round_args="$round_args --carry=$dir/generalists.json"
          else
            note="$note It kept no generalists' answers, so every generalist runs normally."
          fi
        else
          note="$note It kept no round record, so this review is a full round."
        fi
      else
        note="The findings of artifact $id did not read, so every finding is new."
      fi
    fi
  else
    note="The artifacts of earlier reviews could not be told apart, so every finding is new."
  fi
fi
if [ "${skipped:-0}" != 0 ]; then
  note="$note $skipped artifact(s) of this pull request's name were refused: from no run of main's review workflow, or from a run that could not be read."
fi

echo "::notice::$note"
echo "$note" >> "$GITHUB_STEP_SUMMARY"
{
  echo "file=$file"
  echo "round_args=$round_args"
} >> "$GITHUB_OUTPUT"
