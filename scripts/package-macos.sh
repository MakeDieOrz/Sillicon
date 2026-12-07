#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="0.1.0"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"

CARGO_MIRROR_ARGS=()
if [[ "${SILLICON_USE_RSPROXY:-1}" == "1" ]]; then
  CARGO_MIRROR_ARGS=(
    --config 'source.crates-io.replace-with="rsproxy"'
    --config 'source.rsproxy.registry="sparse+https://rsproxy.cn/index/"'
  )
fi

cd "$ROOT_DIR"

echo "==> [1/5] Building Rust binaries for arm64 & x86_64..."
cargo "${CARGO_MIRROR_ARGS[@]}" build --release --offline --target aarch64-apple-darwin -p sillicon-console --bins
cargo "${CARGO_MIRROR_ARGS[@]}" build --release --offline --target x86_64-apple-darwin -p sillicon-console --bins

echo "==> [2/5] Building Swift SilliconAgent Universal (arm64 + x86_64)..."
APP_DIR="$ROOT_DIR/dist/macos/Sillicon.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

swift build --package-path mac-host/SilliconAgent -c release --arch arm64
AGENT_ARM64_BIN="$(swift build --package-path mac-host/SilliconAgent -c release --arch arm64 --show-bin-path)/sillicon-agent"
cp "$AGENT_ARM64_BIN" "$APP_DIR/Contents/MacOS/sillicon-agent.arm64"

swift build --package-path mac-host/SilliconAgent -c release --arch x86_64
AGENT_X64_BIN="$(swift build --package-path mac-host/SilliconAgent -c release --arch x86_64 --show-bin-path)/sillicon-agent"
cp "$AGENT_X64_BIN" "$APP_DIR/Contents/MacOS/sillicon-agent.x86_64"

echo "==> [3/5] Assembling Sillicon.app Universal Bundle..."
lipo -create \
  "$ROOT_DIR/target/aarch64-apple-darwin/release/sillicon" \
  "$ROOT_DIR/target/x86_64-apple-darwin/release/sillicon" \
  -output "$APP_DIR/Contents/MacOS/sillicon"

lipo -create \
  "$ROOT_DIR/target/aarch64-apple-darwin/release/sillicon-cli" \
  "$ROOT_DIR/target/x86_64-apple-darwin/release/sillicon-cli" \
  -output "$APP_DIR/Contents/MacOS/sillicon-cli"

lipo -create \
  "$APP_DIR/Contents/MacOS/sillicon-agent.arm64" \
  "$APP_DIR/Contents/MacOS/sillicon-agent.x86_64" \
  -output "$APP_DIR/Contents/MacOS/sillicon-agent"
rm -f "$APP_DIR/Contents/MacOS/sillicon-agent.arm64" "$APP_DIR/Contents/MacOS/sillicon-agent.x86_64"
chmod +x "$APP_DIR/Contents/MacOS/sillicon" "$APP_DIR/Contents/MacOS/sillicon-cli" "$APP_DIR/Contents/MacOS/sillicon-agent"

cp "$ROOT_DIR/assets/AppIcon.icns" "$APP_DIR/Contents/Resources/AppIcon.icns"
cp "$ROOT_DIR/LICENSE" "$APP_DIR/Contents/Resources/LICENSE"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>sillicon</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.makedieorz.sillicon</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Sillicon</string>
    <key>CFBundleDisplayName</key>
    <string>Sillicon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>14.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>Sillicon connects to macOS hosts over TCP 5900/5950, UDP 5900-5953, and QUIC.</string>
    <key>NSBonjourServices</key>
    <array>
        <string>_sillicon._tcp</string>
    </array>
</dict>
</plist>
EOF

echo "==> [4/5] Signing & verifying Universal Sillicon.app..."
codesign --force --sign - -i "io.github.makedieorz.sillicon.agent" "$APP_DIR/Contents/MacOS/sillicon-agent"
codesign --force --sign - -i "io.github.makedieorz.sillicon.cli" "$APP_DIR/Contents/MacOS/sillicon-cli"
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"
lipo -archs "$APP_DIR/Contents/MacOS/sillicon"
lipo -archs "$APP_DIR/Contents/MacOS/sillicon-agent"

echo "==> [5/5] Creating DMG & PKG installers..."
DMG_STAGING="$ROOT_DIR/dist/macos/dmg_staging"
rm -rf "$DMG_STAGING"
mkdir -p "$DMG_STAGING"
cp -R "$APP_DIR" "$DMG_STAGING/Sillicon.app"
ln -s /Applications "$DMG_STAGING/Applications"

DMG_OUT="$ROOT_DIR/dist/Sillicon-${VERSION}-macOS-Universal.dmg"
rm -f "$DMG_OUT"
hdiutil create -volname "Sillicon ${VERSION}" -srcfolder "$DMG_STAGING" -ov -format UDZO "$DMG_OUT"
rm -rf "$DMG_STAGING"

PKG_OUT="$ROOT_DIR/dist/Sillicon-${VERSION}-macOS-Universal.pkg"
rm -f "$PKG_OUT"
pkgbuild \
  --component "$APP_DIR" \
  --install-location /Applications \
  --identifier "io.github.makedieorz.sillicon" \
  --version "${VERSION}" \
  "$PKG_OUT"

echo "macOS Universal packaging complete:"
ls -lh "$DMG_OUT" "$PKG_OUT"
