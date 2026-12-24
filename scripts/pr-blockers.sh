#!/bin/bash
# Names what blocks a pull request from merging, before anyone reports it
# as waiting only on review: each commit main's ruleset refuses as
# unverified (required_signatures), a merge conflict, a failing check, no
# CI result.
# Exits 1 when it finds a blocker, 2 when it cannot tell.
#
#   scripts/pr-blockers.sh <number>   check a pull request on GitHub
#   scripts/pr-blockers.sh --local    before a push, check that each commit
#                                     not yet on origin/main carries a signature
#
# Needs gh and jq. REPO (owner/name) defaults to the origin remote's.
set -uo pipefail

blocked=0
say() { printf '%s\n' "$*"; blocked=1; }
fail() { printf 'pr-blockers: %s\n' "$*" >&2; exit 2; }

local_check() {
  local sha shas commit header
  shas=$(git rev-list origin/main..HEAD) || fail "no origin/main to compare with"
  for sha in $shas; do
    commit=$(git cat-file commit "$sha") || fail "cannot read commit $sha"
    header=${commit%%$'\n\n'*}
    case $'\n'$header in
      *$'\ngpgsig '*) ;;
      *) say "unsigned: $(git log -1 --format='%h %s' "$sha")" ;;
    esac
  done
  if [ "$blocked" = 1 ]; then
    echo "sign them: git rebase --exec 'git commit --amend --no-edit -S' origin/main"
  fi
}

# Prints every item of a list endpoint as one JSON array. $2 is the jq path
# to the page's array. It reads past the 100th item, so no blocker hides
# beyond the first page.
all_pages() {
  local page=1 body items pages='' count
  while :; do
    body=$(gh api "$1?per_page=100&page=$page") || return 1
    items=$(jq -c "$2" <<<"$body") || return 1
    pages+=$items$'\n'
    count=$(jq 'length' <<<"$items") || return 1
    [ "$count" -lt 100 ] && break
    page=$((page + 1))
  done
  jq -cs 'add // []' <<<"$pages"
}

origin_repo() {
  local url
  url=$(git remote get-url origin) || fail "no origin remote"
  url=${url%.git}
  printf '%s\n' "${url##*github.com[:/]}"
}

pull_check() {
  local n=$1 repo=${REPO:-} pr head state commits unverified checks failing
  [ -n "$repo" ] || repo=$(origin_repo) || exit 2
  pr=$(gh api "repos/$repo/pulls/$n") || fail "cannot read pull request $n of $repo"
  head=$(jq -er .head.sha <<<"$pr") || fail "cannot read the head of pull request $n"
  state=$(jq -r '.mergeable_state // "unknown"' <<<"$pr") || fail "cannot read its merge state"

  commits=$(all_pages "repos/$repo/pulls/$n/commits" .) || fail "cannot read its commits"
  unverified=$(jq -r '.[] | select(.commit.verification.verified | not)
    | "unverified (\(.commit.verification.reason)): \(.sha[0:9]) \(.commit.message | split("\n")[0])"' \
    <<<"$commits") || fail "cannot parse its commits"
  if [ -n "$unverified" ]; then
    say "$unverified"
    echo "main requires verified signatures: the author re-signs these commits and force-pushes (--force-with-lease) the branch"
  fi
  [ "$state" = dirty ] && say "merge conflict with main"
  [ "$state" = behind ] && say "branch is behind main"

  checks=$(all_pages "repos/$repo/commits/$head/check-runs" .check_runs) || fail "cannot read its checks"
  # Two CI runs can sit on one head, the newer having cancelled the older.
  # As in the review gate (latest() in tooling/review-gate), what a replaced
  # run cancelled is left out, then the newest run of each check counts.
  failing=$(jq -r '
    def start: [.started_at, .id];
    map(select(.name == "CI" and .check_suite.id != null)) as $ci
    | [$ci[] | . as $old | select(any($ci[]; .app.id == $old.app.id
        and .check_suite.id != $old.check_suite.id and start > ($old | start)))
      | .check_suite.id] as $replaced
    | map(select(.conclusion != "cancelled" or (.check_suite.id | IN($replaced[]) | not)))
    | group_by(.name) | map(max_by(start))
    | if any(.name == "CI" and .status == "completed") then empty
        else "no CI result on the head: CI still runs or never ran" end,
      (.[] | select(.status == "completed" and (.conclusion | IN("success","neutral","skipped") | not))
        | "failing check: \(.name)")' <<<"$checks") || fail "cannot parse its checks"
  if [ -n "$failing" ]; then
    say "$failing"
    if [[ $failing == *"failing check:"* ]] && jq -e 'any(.status != "completed")' <<<"$checks" >/dev/null; then
      echo "checks still run on the head: a newer CI run may replace a failing one"
    fi
  fi

  if [ "$blocked" = 0 ]; then
    [ "$state" = unknown ] && fail "GitHub has not computed whether it merges; run again shortly"
    echo "no blocker found besides review (mergeable_state: $state)"
  fi
}

case ${1:-} in
  --local) local_check ;;
  '') echo "usage: $0 <pull request number> | --local" >&2; exit 2 ;;
  *) pull_check "$1" ;;
esac
exit "$blocked"
