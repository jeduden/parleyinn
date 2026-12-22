#!/bin/sh
# Starts the core executable built for this platform, in this process's
# place, for the plugin's hooks and MCP server (ADM-01). Windows starts
# parinn.exe beside this file instead. It writes nothing of its own: on
# a platform with no executable it only exits 1, which blocks no tool
# call and no prompt (I9).
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) platform=linux-amd64 ;;
  Linux-aarch64 | Linux-arm64) platform=linux-arm64 ;;
  Darwin-arm64) platform=darwin-arm64 ;;
  *) exit 1 ;;
esac
exec "${0%/*}/$platform/parinn" "$@"
