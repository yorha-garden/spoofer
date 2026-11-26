#!/bin/sh
# Build release binaries and wrap them in dist/YoRHa Spoofer.app.
# spoof-stub sits next to the main binary, where the spoofer looks for it.
set -eu

cd "$(dirname "$0")/.."
cargo build --release

app="dist/YoRHa Spoofer.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/yorha-spoofer target/release/spoof-stub "$app/Contents/MacOS/"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>yorha-spoofer</string>
  <key>CFBundleIdentifier</key><string>dev.yorha.spoofer</string>
  <key>CFBundleName</key><string>YoRHa Spoofer</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$app" >/dev/null 2>&1 || true
echo "built $app"
