#!/usr/bin/env bash
# Checks the code for Windows and macOS on Linux. Luau is C++, which can't be
# compiled for them here. Clippy links nothing, so empty libraries are enough.
set -euo pipefail
if [ "${1:-}" = pretend-to-compile ]; then
  for argument in "${@:2}"; do
    case $argument in
      -out:*) touch "${argument#-out:}" ;;
      *.a) touch "$argument" ;;
    esac
  done
  exit
fi
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
printf '#!/bin/sh\nexec "%s" pretend-to-compile "$@"\n' "$PWD/.github/clippy-other-systems.sh" >"$work/pretend"
chmod +x "$work/pretend"
for target in x86_64_pc_windows_msvc aarch64_apple_darwin; do
  export "CXX_$target=$work/pretend" "AR_$target=$work/pretend"
done
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc --target aarch64-apple-darwin "$@" -- -D warnings
