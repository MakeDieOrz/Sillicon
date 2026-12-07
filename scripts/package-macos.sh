#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RAW_VERSION="${SILLICON_VERSION:-0.1.0}"
VERSION="${RAW_VERSION#v}"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
if [[ -z "${DEVELOPER_DIR:-}" && "${CI:-false}" != "true" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

DEFAULT_OFFLINE=1
if [[ "${CI:-false}" == "true" ]]; then
  DEFAULT_OFFLINE=0
fi

CARGO_MIRROR_ARGS=()
if [[ "${SILLICON_USE_RSPROXY:-${DEFAULT_OFFLINE}}" == "1" ]]; then
  CARGO_MIRROR_ARGS=(
    --config 'source.crates-io.replace-with="rsproxy"'
    --config 'source.rsproxy.registry="sparse+https://rsproxy.cn/index/"'
  )
fi
if [[ "${SILLICON_OFFLINE:-${DEFAULT_OFFLINE}}" == "1" ]]; then
  CARGO_MIRROR_ARGS+=(--offline)
fi

cd "$ROOT_DIR"

echo "==> [1/5] Building Rust binaries for arm64 & x86_64..."
cargo ${CARGO_MIRROR_ARGS[@]+"${CARGO_MIRROR_ARGS[@]}"} build --release --target aarch64-apple-darwin -p sillicon-console --bins
cargo ${CARGO_MIRROR_ARGS[@]+"${CARGO_MIRROR_ARGS[@]}"} build --release --target x86_64-apple-darwin -p sillicon-console --bins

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

DMG_NAME="Sillicon_v${VERSION}.dmg"
DMG_OUT="$ROOT_DIR/dist/${DMG_NAME}"
rm -f "$DMG_OUT" "${DMG_OUT}.sha256"
hdiutil create -volname "Sillicon ${VERSION}" -srcfolder "$DMG_STAGING" -ov -format UDZO "$DMG_OUT"
hdiutil verify "$DMG_OUT"
rm -rf "$DMG_STAGING"
(cd "$ROOT_DIR/dist" && shasum -a 256 "${DMG_NAME}" > "${DMG_NAME}.sha256")

PKG_NAME="Sillicon_v${VERSION}.pkg"
PKG_OUT="$ROOT_DIR/dist/${PKG_NAME}"
rm -f "$PKG_OUT" "${PKG_OUT}.sha256"
pkgbuild \
  --component "$APP_DIR" \
  --install-location /Applications \
  --identifier "io.github.makedieorz.sillicon" \
  --version "${VERSION}" \
  "$PKG_OUT"
(cd "$ROOT_DIR/dist" && shasum -a 256 "${PKG_NAME}" > "${PKG_NAME}.sha256")

echo "macOS Universal packaging complete:"
ls -lh "$DMG_OUT" "${DMG_OUT}.sha256" "$PKG_OUT" "${PKG_OUT}.sha256"
