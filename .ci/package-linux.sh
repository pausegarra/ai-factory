#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked -p factory-desktop
version=$(awk -F'"' '/^version =/ {print $2; exit}' crates/factory-desktop/Cargo.toml)
out="${CARGO_TARGET_DIR:-target}/release"
mkdir -p "$out/bundle"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pkg="$work/ai-factory"
install -Dm755 "$out/factory-desktop" "$pkg/usr/bin/ai-factory-desktop"
install -Dm644 crates/factory-desktop/assets/128x128.png "$pkg/usr/share/icons/hicolor/128x128/apps/dev.aifactory.desktop.png"
mkdir -p "$pkg/usr/share/applications" "$pkg/DEBIAN"
cat > "$pkg/usr/share/applications/dev.aifactory.desktop.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=AI Factory
Exec=ai-factory-desktop
Icon=dev.aifactory.desktop
Categories=Development;
DESKTOP
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: ai-factory
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: AI Factory
Depends: git, libgtk-3-0, libayatana-appindicator3-1, libxkbcommon-x11-0, libvulkan1, libnotify-bin, libsecret-1-0
Description: Local GitHub workflow automation with CLI agents
CONTROL
dpkg-deb --root-owner-group --build "$pkg" "$out/bundle/AI-Factory-$version.deb"
if [[ ${1:-} == --appimage ]]; then
    mv "$pkg/DEBIAN" "$work/control"
    cp "$pkg/usr/share/applications/dev.aifactory.desktop.desktop" "$pkg/"
    cp crates/factory-desktop/assets/128x128.png "$pkg/dev.aifactory.desktop.png"
    ln -s usr/bin/ai-factory-desktop "$pkg/AppRun"
    appimagetool "$pkg" "$out/bundle/AI-Factory-$version.AppImage"
fi
