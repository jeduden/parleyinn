#!/usr/bin/env bash
# Runs ONE check of the list, after holding its entry in the list to the
# entry digest `parinn result-receipt plan` named (ENG-42). A project
# copies this template and owns its copy.
#
# Run it once per check, each call as its own Bash tool call of the
# editing run, exactly as `parinn result-receipt plan --checks LIST
# --script PATH --run COMMAND` prints it: never in a loop, never from one
# script that runs them all, never inside a longer command. The run's
# transcript records the call and whether it failed (its tool result's
# structural is_error field), and `parinn result-receipt make` finds the
# call there byte for byte: that capture is the check's result, an own
# check (LANE-05). No results file is written; the record is the capture.
#
# usage: check.sh --checks LIST --entry HEX --run COMMAND NAME
#   LIST     the list of checks: one per line, fields separated by |, the
#            name first; empty lines and # lines say nothing
#   HEX      the SHA-256 of NAME's line in LIST, its newline excluded, as
#            plan prints it
#   COMMAND  the program that runs one check, given NAME as its argument:
#            one path with no white space; for this repository
#            scripts/ci-gate.sh
#   NAME     the check to run
#
# It exits with the check's own exit status, 0 for a pass, and 2, having
# run nothing, for a wrong command line, a NAME the list does not hold
# once, or a line whose digest is not HEX.
set -Eeuo pipefail

usage() {
  echo "usage: check.sh --checks LIST --entry HEX --run COMMAND NAME" >&2
  exit 2
}

checks="" entry="" run="" name=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --checks) [ "$#" -ge 2 ] || usage; checks="$2"; shift 2 ;;
    --entry) [ "$#" -ge 2 ] || usage; entry="$2"; shift 2 ;;
    --run) [ "$#" -ge 2 ] || usage; run="$2"; shift 2 ;;
    -*) usage ;;
    *) [ -z "$name" ] || usage; name="$1"; shift ;;
  esac
done
{ [ -n "$checks" ] && [ -n "$entry" ] && [ -n "$run" ] && [ -n "$name" ]; } || usage
[ -r "$checks" ] || { echo "check.sh: cannot read $checks" >&2; exit 2; }
case "$name$run" in *[[:space:]]*) echo "check.sh: NAME and COMMAND hold no white space" >&2; exit 2 ;; esac

# The line whose first field, trimmed, is NAME, kept byte for byte.
line="" found=0
while IFS= read -r text || [[ -n $text ]]; do
  case "$text" in "#"*) continue ;; esac
  first="${text%%|*}"
  first="${first#"${first%%[![:space:]]*}"}"
  first="${first%"${first##*[![:space:]]}"}"
  [ "$first" = "$name" ] || continue
  found=$((found + 1))
  line="$text"
done < "$checks"
if [ "$found" -ne 1 ]; then
  echo "check.sh: $name is not a check of $checks once" >&2
  exit 2
fi

if command -v sha256sum > /dev/null; then
  digest="$(printf '%s' "$line" | sha256sum)"
else
  digest="$(printf '%s' "$line" | shasum -a 256)"
fi
digest="${digest%% *}"
if [ "$digest" != "$entry" ]; then
  echo "check.sh: $name's entry in $checks is not the one planned" >&2
  exit 2
fi

status=0
"$run" "$name" || status=$?
echo "check.sh: $name exited $status" >&2
exit "$status"
