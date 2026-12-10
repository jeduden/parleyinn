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

pull_check() {
  local n=$1 repo=${REPO:-} pr head state
  if [ -z "$repo" ]; then
    repo=$(git remote get-url origin | sed -E 's#^.*github\.com[:/]##; s#\.git$##') || fail "no origin remote"
  fi
  pr=$(gh api "repos/$repo/pulls/$n") || fail "cannot read pull request $n of $repo"
  head=$(jq -r .head.sha <<<"$pr")
  state=$(jq -r .mergeable_state <<<"$pr")

  local commits unverified
  commits=$(gh api "repos/$repo/pulls/$n/commits?per_page=100") || fail "cannot read its commits"
  unverified=$(jq -r '.[] | select(.commit.verification.verified | not)
    | "unverified (\(.commit.verification.reason)): \(.sha[0:9]) \(.commit.message | split("\n")[0])"' <<<"$commits")
  if [ -n "$unverified" ]; then
    say "$unverified"
    echo "main requires verified signatures: the author re-signs these commits and force-pushes the branch"
  fi
  [ "$state" = dirty ] && say "merge conflict with main"
  [ "$state" = behind ] && say "branch is behind main"

  local failing
  failing=$(gh api "repos/$repo/commits/$head/check-runs?per_page=100" --jq \
    '.check_runs[] | select(.conclusion | IN("failure","cancelled","timed_out")) | "failing check: \(.name)"') ||
    fail "cannot read its checks"
  [ -n "$failing" ] && say "$failing"

  [ "$blocked" = 0 ] && echo "no blocker found besides review (mergeable_state: $state)"
}

case ${1:-} in
  --local) local_check ;;
  '') echo "usage: $0 <pull request number> | --local" >&2; exit 2 ;;
  *) pull_check "$1" ;;
esac
exit "$blocked"
