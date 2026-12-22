#!/bin/sh
# Builds the Claude Code plugin (ADM-01) from plugin/bundle and the
# release build's executables, named as build.yml names them.
#
# usage: plugin/build.sh DIST OUT
#   DIST  the directory that holds parinn-<platform> for each platform
#   OUT   the plugin directory to create; it must not exist
set -eu

dist=${1:?usage: plugin/build.sh DIST OUT}
out=${2:?usage: plugin/build.sh DIST OUT}
if [ -e "$out" ]; then
  echo "build.sh: $out exists" >&2
  exit 1
fi

cp -R "${0%/*}/bundle" "$out"
mkdir -p "$out/core"
# The command every registration names; its source keeps the .sh that
# says which review specialist reads it.
cp "${0%/*}/launcher.sh" "$out/core/parinn"

# carry ARTIFACT PATH: one platform's executable, at PATH in the plugin.
carry() {
  mkdir -p "$out/${2%/*}"
  cp "$dist/$1" "$out/$2"
  chmod 0755 "$out/$2"
}

carry parinn-linux-amd64 core/linux-amd64/parinn
carry parinn-linux-arm64 core/linux-arm64/parinn
carry parinn-darwin-arm64 core/darwin-arm64/parinn
carry parinn-windows-amd64.exe core/parinn.exe
chmod 0755 "$out/core/parinn"
