#!/usr/bin/env bash
# Decides ENG-15's benchmark gate in CI's benchmark job. When the head
# and the base built the same programs it passes with nothing sampled.
# Else it pools every shard's samples and runs the head's gate, which
# fails naming each benchmark that regressed.
#
# Reads $RUNNER_TEMP/suites/{head,base}, each side's programs,
# $RUNNER_TEMP/shards, the shards' samples, and $RUNNER_TEMP/base, the
# base's checkout. Writes $RUNNER_TEMP/samples and the job summary.
#
# usage: scripts/benchmark-gate.sh
set -Eeuo pipefail

chmod +x "$RUNNER_TEMP"/suites/*/*
head="$RUNNER_TEMP/suites/head"
base="$RUNNER_TEMP/suites/base"
out="$RUNNER_TEMP/samples"
mkdir -p "$out"
# Compared here again, not read from the shard, so no run
# passes unsampled unless this job saw the two sides match.
if [ -d "$base" ] && diff -rq "$head" "$base"; then
  echo "the head and the base built the same programs, byte for byte, so no benchmark can have regressed and none was sampled" \
    | tee "$out/report.md" >> "$GITHUB_STEP_SUMMARY"
  exit 0
fi
# Each shard's samples under a stratum line naming the shard,
# which the gate pairs across the two sides.
pool() {
  for dir in "$RUNNER_TEMP"/shards/benchmark-samples-*/; do
    shard="$(basename "$dir")"
    { echo "# stratum ${shard#benchmark-samples-}"; cat "$dir/$1.samples"; } >> "$out/$1.samples"
  done
}
pool head
if ls "$RUNNER_TEMP"/shards/*/no-base >/dev/null 2>&1; then
  msg="the base has no benchmark suite to compare with; the head's suite ran"
  echo "::warning::$msg"
  echo "$msg" >> "$GITHUB_STEP_SUMMARY"
  exit 0
fi
pool base
status=0
# A regression the head's record accepts, and the base's does
# not yet, passes as accepted (ENG-15).
"$head/benchmark" gate --base "$out/base.samples" --head "$out/head.samples" \
  --accepted "$GITHUB_WORKSPACE/tooling/benchmark/accepted.txt" \
  --accepted-on-base "$RUNNER_TEMP/base/tooling/benchmark/accepted.txt" \
  > "$out/report.md" 2> "$out/failures.txt" || status=$?
tee -a "$GITHUB_STEP_SUMMARY" < "$out/report.md"
while IFS= read -r line; do
  echo "::error title=benchmark gate::${line#benchmark: }"
done < "$out/failures.txt"
exit "$status"
