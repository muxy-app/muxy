#!/bin/bash
# Guest account, piped over stdin: bash -s <work folder> < import-source.sh. The work folder W
# (absolute, or relative to the home folder) holds the archive from export-source.py as
# W/source.tar; the source goes to W/src, and the previous tree to W/src-previous.*.
set -euo pipefail
W="${1:?Usage: import-source.sh <work folder>}"
case "$W" in /*) ;; *) W="$HOME/$W" ;; esac
test -d "$W" || { echo "no work folder $W: lease the VM first" >&2; exit 1; }
archive="$W/source.tar"
# The work folder under ~/work is the sandbox: mark it so the guest helper's fixtures run.
mkdir -p "$W/share"
test -f "$W/share/managed" || printf 'Muxy E2E work folder\n' > "$W/share/managed"
stage="$(mktemp -d "$W/.src-import.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
tar -xmf "$archive" -C "$stage"
test -f "$stage/Cargo.toml"
test -f "$stage/Cargo.lock"
test -f "$stage/crates/muxy-app/Cargo.toml"
if [ -e "$W/src" ]; then
  # Extracted paths carry the import time. Unchanged files, and directories with the same entries,
  # keep the old time so Cargo reuses their build.
  (cd "$stage" && find . -type f -print0) | while IFS= read -r -d '' file; do
    if [ -f "$W/src/$file" ] && cmp -s "$W/src/$file" "$stage/$file"; then
      touch -r "$W/src/$file" "$stage/$file"
    fi
  done
  (cd "$stage" && find . -mindepth 1 -type d -print0) | while IFS= read -r -d '' dir; do
    if [ -d "$W/src/$dir" ] && [ "$(ls -A "$W/src/$dir")" = "$(ls -A "$stage/$dir")" ]; then
      touch -r "$W/src/$dir" "$stage/$dir"
    fi
  done
  previous="$(mktemp -d "$W/src-previous.XXXXXX")"
  rmdir "$previous"
  mv "$W/src" "$previous"
  printf 'Previous source: %s\n' "$previous"
fi
mv "$stage" "$W/src"
trap - EXIT
printf 'Source ready: %s\n' "$W/src"
