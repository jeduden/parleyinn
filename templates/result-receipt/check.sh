#!/usr/bin/env bash
# Runs ONE check of the list and records `<name> <exit status>` in a
# results file, the file `parinn result-receipt make --results` reads
# (ENG-42). A project copies this template and owns its copy.
#
# Call it once per check, each call as its own tool call of the editing
# run, never in a loop and never from one script that runs them all: a
# check's result is an own check (LANE-05) only when the run itself ran
# the check, and one tool call per check is what shows that. The list of
# checks comes from the default branch; `parinn result-receipt plan
# --checks LIST` names each check to run.
#
# usage: check.sh --checks LIST --results FILE --run COMMAND NAME
#   LIST     the list of checks: one per line, fields separated by |, the
#            name first; empty lines and # lines say nothing
#   FILE     the results file; a result for NAME already in it is replaced
#   COMMAND  the program that runs one check, given NAME as its argument;
#            for this repository: scripts/ci-gate.sh
#   NAME     the check to run
#
# It exits with the check's own exit status, 0 for a pass, and 2 for a
# wrong command line or a NAME the list does not hold.
set -Eeuo pipefail

usage() {
  echo "usage: check.sh --checks LIST --results FILE --run COMMAND NAME" >&2
  exit 2
}

checks="" results="" run="" name=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --checks) [ "$#" -ge 2 ] || usage; checks="$2"; shift 2 ;;
    --results) [ "$#" -ge 2 ] || usage; results="$2"; shift 2 ;;
    --run) [ "$#" -ge 2 ] || usage; run="$2"; shift 2 ;;
    -*) usage ;;
    *) [ -z "$name" ] || usage; name="$1"; shift ;;
  esac
done
{ [ -n "$checks" ] && [ -n "$results" ] && [ -n "$run" ] && [ -n "$name" ]; } || usage
[ -r "$checks" ] || { echo "check.sh: cannot read $checks" >&2; exit 2; }

# A name with white space could not be read back from a results line.
case "$name" in *[[:space:]]*) echo "check.sh: bad check name" >&2; exit 2 ;; esac

listed=no
while IFS='|' read -r first _ || [[ -n $first ]]; do
  case "$first" in "" | "#"*) continue ;; esac
  first="${first#"${first%%[![:space:]]*}"}"
  first="${first%"${first##*[![:space:]]}"}"
  [ "$first" = "$name" ] && listed=yes
done < "$checks"
if [ "$listed" != yes ]; then
  echo "check.sh: $name is not a check of $checks" >&2
  exit 2
fi

read -r -a command <<< "$run"
[ "${#command[@]}" -gt 0 ] || usage
status=0
"${command[@]}" "$name" || status=$?

# Replace an earlier result for this check, then record this one. The
# first field is compared exactly; awk exits 0 on no match, so a failure
# here is a real read error.
touch "$results"
tmp="$(mktemp "${results}.XXXXXX")"
trap 'rm -f "$tmp"' EXIT
awk -v name="$name" '$1 != name' "$results" > "$tmp"
printf '%s %s\n' "$name" "$status" >> "$tmp"
mv "$tmp" "$results"

echo "check.sh: $name exited $status" >&2
exit "$status"
