#!/bin/bash
# Collects the /consent comments a CODEOWNERS owner in main wrote on the
# pull request into stakeholder-comments.json, each with the diff
# digests it consents to (ENG-21).
#
# A comment counts only when it is an issue comment whose whole body is
# /consent, that no GitHub App posted on the owner's behalf and that was
# never edited. A pull-request review does not count: GitHub does not
# say which app posted one. The comment consents to the diffs the last
# review of the reviewer app before it listed, which that review's last
# line carries (scripts/review-post.sh); no earlier review, or one that
# lists none, means it consents to nothing.
#
# By the same rule it keeps the stakeholder's rulings on findings
# (ENG-37), the comments that start with `ruling:`, in rulings.json under
# the runner's temporary directory, outside the trees the agents read,
# with how many lines, the empty ones aside, the others that start so and
# are not the stakeholder's hold (I6). Each line is one ruling, and
# `review-run` alone reads what it says.
#
# Run by .github/workflows/review.yml, which hands it its values in
# the environment; it takes the shell's default, no pipefail.
set -e

owners=$(grep -v '^#' .github/CODEOWNERS \
  | grep -oE '@[A-Za-z0-9-]+(/[A-Za-z0-9_.-]+)?' | grep -v / \
  | tr -d @ | sort -u | jq -R . | jq -sc .)
# Each listing is read into a variable first, so one that fails fails
# the step here.
comments=$(gh api --paginate "repos/$REPO/issues/$PULL/comments" \
  --jq '.[] | {author: .user.login, at: .created_at, updated: .updated_at,
    app: (.performed_via_github_app != null), body}')
reviews=$(gh api --paginate "repos/$REPO/pulls/$PULL/reviews" \
  --jq '.[] | select(.user.login == "jeduden-review-agent[bot]")
    | {at: .submitted_at, body}')
# Whether a comment is one a CODEOWNERS owner made and left as it was.
counts='def counts: select(.author as $a | $owners | index($a))
    | select(.app | not)
    | select(.at == .updated);'
jq -n --argjson owners "$owners" \
  --slurpfile comments <(printf '%s\n' "$comments") "$counts"'
  def lines: [ .[].body | splits("[\\r\\n]+") | select(test("\\S")) ] | length;
  [ $comments[] | select(.body // "" | test("^\\s*ruling:"; "i")) ] as $all
    | [ $all[] | counts | { at, body } ] as $kept
    | { comments: $kept, refused: (($all | lines) - ($kept | lines)) }' \
  > "$RUNNER_TEMP/rulings.json"
jq -n --argjson owners "$owners" \
  --slurpfile comments <(printf '%s\n' "$comments") \
  --slurpfile reviews <(printf '%s\n' "$reviews") "$counts"'
  # The digests a review lists on its last line, or none.
  def listed: (.body // "" | gsub("\r"; "") | split("\n")
      | map(select(test("\\S"))) | last // "")
    | (capture("^<!-- consent-digests: (?<json>\\{.*\\}) -->$") // null)
    | if . == null then {} else .json | fromjson end;
  [ $comments[]
    | counts
    | select((.body // "" | gsub("^\\s+|\\s+$"; "")) == "/consent")
    | . as $c
    | { author, at,
        files: ([ $reviews[] | select(.at < $c.at) ] | sort_by(.at)
          | last | if . == null then {} else listed end) } ]' \
  > stakeholder-comments.json
