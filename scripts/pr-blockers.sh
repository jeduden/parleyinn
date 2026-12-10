#!/bin/bash
# Names what blocks a pull request from merging, before anyone reports it
# as waiting only on review: each commit main's ruleset refuses as
# unverified (required_signatures), a merge conflict, a failing check.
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
  local sha shas header
  shas=$(git rev-list origin/main..HEAD) || fail "no origin/main to compare with"
  for sha in $shas; do
    header=$(git cat-file commit "$sha" | sed '/^$/q')
    grep -q '^gpgsig' <<<"$header" ||
      say "unsigned: $(git log -1 --format='%h %s' "$sha")"
  done
  if [ "$blocked" = 1 ]; then
    echo "sign them: git rebase --exec 'git commit --amend --no-edit -S' origin/main"
  fi
}

# Prints the items of every page of a list endpoint, one JSON array per
# page; $2 is the jq path to the array. Reads past the 100th item, so no
# blocker hides beyond the first page.
all_pages() {
  local page=1 body count
  while :; do
    body=$(gh api "$1?per_page=100&page=$page") || return 1
    count=$(jq "$2 | length" <<<"$body") || return 1
    jq -c "$2" <<<"$body"
    [ "$count" -lt 100 ] && return 0
    page=$((page + 1))
  done
}

pull_check() {
  local n=$1 repo=${REPO:-} pr head state
  if [ -z "$repo" ]; then
    repo=$(git remote get-url origin | sed -E 's#^.*github\.com[:/]##; s#\.git$##') || fail "no origin remote"
  fi
  pr=$(gh api "repos/$repo/pulls/$n") || fail "cannot read pull request $n of $repo"
  head=$(jq -r .head.sha <<<"$pr")
  state=$(jq -r .mergeable_state <<<"$pr")

  local commits unverified
  commits=$(all_pages "repos/$repo/pulls/$n/commits" .) || fail "cannot read its commits"
  unverified=$(jq -rs 'add | .[] | select(.commit.verification.verified | not)
    | "unverified (\(.commit.verification.reason)): \(.sha[0:9]) \(.commit.message | split("\n")[0])"' <<<"$commits")
  if [ -n "$unverified" ]; then
    say "$unverified"
    echo "main requires verified signatures: the author re-signs these commits and force-pushes the branch"
  fi
  [ "$state" = dirty ] && say "merge conflict with main"
  [ "$state" = behind ] && say "branch is behind main"

  local failing checks
  checks=$(all_pages "repos/$repo/commits/$head/check-runs" .check_runs) || fail "cannot read its checks"
  failing=$(jq -rs 'add | .[] | select(.conclusion | IN("failure","cancelled","timed_out"))
    | "failing check: \(.name)"' <<<"$checks")
  [ -n "$failing" ] && say "$failing"

  if [ "$blocked" = 0 ]; then
    case $state in
      unknown | null | '') fail "GitHub has not computed whether it merges; run again shortly" ;;
    esac
    echo "no blocker found besides review (mergeable_state: $state)"
  fi
}

case ${1:-} in
  --local) local_check ;;
  '') echo "usage: $0 <pull request number> | --local" >&2; exit 2 ;;
  *) pull_check "$1" ;;
esac
exit "$blocked"
