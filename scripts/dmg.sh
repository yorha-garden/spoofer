#!/bin/sh
# Pack dist/YoRHa Spoofer.app into a compressed DMG with an Applications shortcut,
# so it installs by drag and drop. Run scripts/bundle.sh first.
# Usage: scripts/dmg.sh [output.dmg]
set -eu

cd "$(dirname "$0")/.."
app="dist/YoRHa Spoofer.app"
[ -d "$app" ] || { echo "missing $app; run scripts/bundle.sh first" >&2; exit 1; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${1:-"dist/YoRHa-Spoofer-$version-macos-arm64.dmg"}

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
# ditto keeps the code signature and extended attributes.
ditto "$app" "$stage/YoRHa Spoofer.app"
ln -s /Applications "$stage/Applications"

rm -f "$out"
# hdiutil sometimes fails with "Resource busy" on CI runners, so retry a few times.
for attempt in 1 2 3; do
  if hdiutil create -volname "YoRHa Spoofer" -srcfolder "$stage" -format UDZO -fs HFS+ "$out" >/dev/null; then
    echo "built $out"
    exit 0
  fi
  echo "hdiutil failed (attempt $attempt), retrying" >&2
  sleep 5
done
exit 1
