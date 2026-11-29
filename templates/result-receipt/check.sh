#!/usr/bin/env bash
# Runs ONE check of the list, after holding its entry in the list to the
# entry digest `parinn result-receipt plan` named (ENG-42). A project
# copies this template and owns its copy.
#
# Run it once per check, each call as its own Bash tool call of the
# editing run, exactly as `parinn result-receipt plan --checks LIST
# --script PATH --program PROGRAM` prints it: never in a loop, never from one
# script that runs them all, never inside a longer command. The run's
# transcript records the call and whether it failed (its tool result's
# structural is_error field), and `parinn result-receipt make` finds the
# call there byte for byte: the call and its tool result are the check's
# result in the record: an own check (LANE-05) once a worktree checkpoint
# binds its tree, a claim until then. No results file is written.
#
# usage: check.sh --checks LIST --entry-digest HEX [--os-user USER]
#                 --program PROGRAM NAME
#   LIST     the list of checks: one per line, fields separated by |, the
#            name first; empty lines and # lines say nothing
#   HEX      the SHA-256 of NAME's line in LIST, its newline excluded, as
#            plan prints it
#   USER     the unprivileged OS user to run the check as, in a process tree
#            of its own (unshare --pid --fork --mount-proc --kill-child,
#            then setpriv --reuid and --regid of its uid and primary group,
#            --init-groups), run as root, so the check
#            cannot read the node's device key or its home; plan --os-user
#            names it in each planned command. Some tests fail as root.
#            A USER whose uid is 0 or the caller's own confines nothing,
#            so it is refused. The check starts through env -i with only
#            PATH, HOME set to USER's home directory, and LANG, CARGO_HOME,
#            RUSTUP_HOME and TMPDIR where they are set, so no other variable
#            of the caller's, a credential say, reaches it.
#            The user needs to read the toolchain and a cargo registry
#            cache, which the node's setup provides: on a node where both
#            sit under /root, mode 700, the user cannot reach them.
#   PROGRAM  the program that runs one check, given NAME as its argument:
#            one path with no white space; for this repository
#            scripts/ci-gate.sh
#   NAME     the check to run
#
# It exits with the check's own exit status, 0 for a pass, and 2, having
# run nothing, for a wrong command line, a NAME the list does not hold
# once, a line whose digest is not HEX, or a USER that does not exist or
# whose uid is 0 or the caller's.
set -Eeuo pipefail

usage() {
  echo "usage: check.sh --checks LIST --entry-digest HEX [--os-user USER] --program PROGRAM NAME" >&2
  exit 2
}

checks="" entry="" user="" program="" name=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --checks) [ "$#" -ge 2 ] || usage; checks="$2"; shift 2 ;;
    --entry-digest) [ "$#" -ge 2 ] || usage; entry="$2"; shift 2 ;;
    --os-user) [ "$#" -ge 2 ] || usage; user="$2"; shift 2 ;;
    --program) [ "$#" -ge 2 ] || usage; program="$2"; shift 2 ;;
    -*) usage ;;
    *) [ -z "$name" ] || usage; name="$1"; shift ;;
  esac
done
{ [ -n "$checks" ] && [ -n "$entry" ] && [ -n "$program" ] && [ -n "$name" ]; } || usage
[ -r "$checks" ] || { echo "check.sh: cannot read $checks" >&2; exit 2; }
case "$name$program$user" in *[[:space:]]*) echo "check.sh: NAME, PROGRAM and USER hold no white space" >&2; exit 2 ;; esac
case "$user" in -*) echo "check.sh: bad USER" >&2; exit 2 ;; esac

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

# As USER, under its own uid and primary group, in a process tree of its
# own that ends with the check, with an environment of the allowed
# variables alone.
confine=()
if [ -n "$user" ]; then
  uid="$(id -u -- "$user" 2> /dev/null)" && gid="$(id -g -- "$user" 2> /dev/null)" &&
    home="$(getent passwd -- "$user" 2> /dev/null | cut -d: -f6)" && [ -n "$home" ] ||
    { echo "check.sh: no user $user" >&2; exit 2; }
  if [ "$uid" -eq 0 ] || [ "$uid" -eq "$(id -u)" ]; then
    echo "check.sh: $user is root or the caller, so it confines nothing" >&2
    exit 2
  fi
  allowed=("PATH=$PATH" "HOME=$home")
  for variable in LANG CARGO_HOME RUSTUP_HOME TMPDIR; do
    [ -z "${!variable+set}" ] || allowed+=("$variable=${!variable}")
  done
  confine=(unshare --pid --fork --mount-proc --kill-child
    setpriv --reuid="$uid" --regid="$gid" --init-groups env -i "${allowed[@]}")
fi
status=0
${confine[@]+"${confine[@]}"} "$program" "$name" || status=$?
echo "check.sh: $name exited $status" >&2
exit "$status"
