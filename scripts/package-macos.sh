#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RAW_VERSION="${SILLICON_VERSION:-0.1.0}"
VERSION="${RAW_VERSION#v}"
DEFAULT_SPARKLE_PUBLIC_ED_KEY="URaatD3krDjd2m9wQwLgeBM9HrImLgW1886pRxjxcxM="
SPARKLE_PUB_KEY="${SILLICON_SPARKLE_PUBLIC_ED_KEY:-${DEFAULT_SPARKLE_PUBLIC_ED_KEY}}"
SU_FEED_URL="${SILLICON_SU_FEED_URL:-https://github.com/MakeDieOrz/Sillicon/releases/latest/download/appcast.xml}"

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

if [[ -n "${SILLICON_BUILD_VERSION:-}" ]]; then
  BUILD_VERSION="$SILLICON_BUILD_VERSION"
else
  BUILD_VERSION="$(git rev-list --count HEAD 2>/dev/null || echo 1)"
fi
if ! [[ "$BUILD_VERSION" =~ ^[0-9]+$ ]] || [[ "$BUILD_VERSION" -lt 1 ]]; then
  BUILD_VERSION="1"
fi

echo "==> [1/5] Building Rust binaries for arm64 & x86_64..."
cargo ${CARGO_MIRROR_ARGS[@]+"${CARGO_MIRROR_ARGS[@]}"} build --release --target aarch64-apple-darwin -p sillicon-console --bins
cargo ${CARGO_MIRROR_ARGS[@]+"${CARGO_MIRROR_ARGS[@]}"} build --release --target x86_64-apple-darwin -p sillicon-console --bins

echo "==> [2/5] Building Swift SilliconAgent Universal (arm64 + x86_64)..."
APP_DIR="$ROOT_DIR/dist/macos/Sillicon.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$APP_DIR/Contents/Frameworks"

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

if [[ "${SILLICON_SKIP_SPARKLE:-0}" != "1" ]]; then
  SPARKLE_FW="$(SILLICON_OFFLINE="${SILLICON_OFFLINE:-${DEFAULT_OFFLINE}}" bash "$ROOT_DIR/scripts/fetch-sparkle.sh")"
  ditto "$SPARKLE_FW" "$APP_DIR/Contents/Frameworks/Sparkle.framework"
fi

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
    <string>app.makedie.Sillicon</string>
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
    <string>${BUILD_VERSION}</string>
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
    <key>SUFeedURL</key>
    <string>${SU_FEED_URL}</string>
    <key>SUPublicEDKey</key>
    <string>${SPARKLE_PUB_KEY}</string>
    <key>SUEnableAutomaticChecks</key>
    <true/>
</dict>
</plist>
EOF
plutil -lint "$APP_DIR/Contents/Info.plist"

echo "==> [4/5] Signing & verifying Universal Sillicon.app..."
DEFAULT_LOCAL_SIGN="auto"
if [[ "${CI:-false}" == "true" ]]; then
  DEFAULT_LOCAL_SIGN="0"
fi
LOCAL_SIGN_MODE="${SILLICON_LOCAL_SIGN:-${DEFAULT_LOCAL_SIGN}}"

SIGN_IDENTITY="-"
SIGN_SHA1=""
if [[ "$LOCAL_SIGN_MODE" == "1" || "$LOCAL_SIGN_MODE" == "auto" ]]; then
  SIGN_SHA1="$(/usr/bin/security find-identity -v -p codesigning 2>/dev/null \
    | awk '!/CSSMERR_TP_/ && /"(MakeDieOrz|MacOver) Local Signer"/ { print $2; exit }' || true)"
  if [[ "$SIGN_SHA1" =~ ^[0-9A-Fa-f]{40}$ ]]; then
    SIGN_SHA1="$(printf '%s' "$SIGN_SHA1" | tr '[:lower:]' '[:upper:]')"
    SIGN_IDENTITY="$SIGN_SHA1"
    echo "    Using org-shared local signing identity: $SIGN_SHA1"
  elif [[ "$LOCAL_SIGN_MODE" == "1" ]]; then
    echo "error: SILLICON_LOCAL_SIGN=1 requested, but 'MakeDieOrz Local Signer' was not found. Run: sillicon-cli local-sign setup" >&2
    exit 1
  else
    echo "    No local signer identity found; falling back to ad-hoc signing (-)"
  fi
else
  echo "    Signing with ad-hoc identity (-)"
fi

sign_target() {
  local target="$1"
  shift
  codesign --force --sign "$SIGN_IDENTITY" "$@" "$target"
}

SPARKLE_BUNDLE="$APP_DIR/Contents/Frameworks/Sparkle.framework"
if [[ -d "$SPARKLE_BUNDLE" ]]; then
  if [[ -e "$SPARKLE_BUNDLE/Versions/B/Autoupdate" ]]; then
    sign_target "$SPARKLE_BUNDLE/Versions/B/Autoupdate"
  fi
  if [[ -d "$SPARKLE_BUNDLE/Versions/B/Updater.app" ]]; then
    sign_target "$SPARKLE_BUNDLE/Versions/B/Updater.app"
  fi
  if [[ -d "$SPARKLE_BUNDLE/Versions/B/XPCServices/Downloader.xpc" ]]; then
    sign_target "$SPARKLE_BUNDLE/Versions/B/XPCServices/Downloader.xpc"
  fi
  if [[ -d "$SPARKLE_BUNDLE/Versions/B/XPCServices/Installer.xpc" ]]; then
    sign_target "$SPARKLE_BUNDLE/Versions/B/XPCServices/Installer.xpc"
  fi
  sign_target "$SPARKLE_BUNDLE"
fi

sign_target "$APP_DIR/Contents/MacOS/sillicon-agent" -i "app.makedie.Sillicon.agent"
sign_target "$APP_DIR/Contents/MacOS/sillicon-cli" -i "app.makedie.Sillicon.cli"

if [[ -n "$SIGN_SHA1" ]]; then
  sign_target "$APP_DIR" \
    --requirements "=designated => identifier \"app.makedie.Sillicon\" and certificate leaf = H\"${SIGN_SHA1}\""
else
  sign_target "$APP_DIR"
fi

codesign --verify --deep --strict --verbose=2 "$APP_DIR"
codesign -dv "$APP_DIR/Contents/MacOS/sillicon-agent" 2>&1 | grep -F "Identifier=app.makedie.Sillicon.agent" >/dev/null
codesign -dv "$APP_DIR/Contents/MacOS/sillicon-cli" 2>&1 | grep -F "Identifier=app.makedie.Sillicon.cli" >/dev/null
lipo -archs "$APP_DIR/Contents/MacOS/sillicon"
lipo -archs "$APP_DIR/Contents/MacOS/sillicon-agent"

echo "==> [5/5] Creating DMG & PKG installers..."
DMG_STAGING="$ROOT_DIR/dist/macos/dmg_staging"
rm -rf "$DMG_STAGING"
mkdir -p "$DMG_STAGING"
ditto "$APP_DIR" "$DMG_STAGING/Sillicon.app"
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
  --identifier "app.makedie.Sillicon" \
  --version "${VERSION}" \
  "$PKG_OUT"
(cd "$ROOT_DIR/dist" && shasum -a 256 "${PKG_NAME}" > "${PKG_NAME}.sha256")

echo "macOS Universal packaging complete:"
ls -lh "$DMG_OUT" "${DMG_OUT}.sha256" "$PKG_OUT" "${PKG_OUT}.sha256"
