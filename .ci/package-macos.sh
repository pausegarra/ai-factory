#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked -p factory-desktop
version=$(awk -F'"' '/^version =/ {print $2; exit}' crates/factory-desktop/Cargo.toml)
out="${CARGO_TARGET_DIR:-target}/release"
app="$out/bundle/macos/AI Factory.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$out/factory-desktop" "$app/Contents/MacOS/ai-factory-desktop"
cp crates/factory-desktop/assets/icon.icns "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>AI Factory</string>
<key>CFBundleIdentifier</key><string>dev.aifactory.desktop</string>
<key>CFBundleExecutable</key><string>ai-factory-desktop</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSMinimumSystemVersion</key><string>12.0</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
if [[ ${1:-} != --app-only ]]; then
    staging=$(mktemp -d)
    trap 'rm -rf "$staging"' EXIT
    ditto "$app" "$staging/AI Factory.app"
    ln -s /Applications "$staging/Applications"
    hdiutil create -ov -format UDZO -volname "AI Factory" -srcfolder "$staging" "$out/bundle/AI-Factory-$version.dmg"
fi
