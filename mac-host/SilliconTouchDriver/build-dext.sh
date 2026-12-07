#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$ROOT_DIR/../.." && pwd)"
if [[ -z "${DEVELOPER_DIR:-}" && "${CI:-false}" != "true" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

DK_VERSION="$(xcrun --sdk driverkit --show-sdk-version)"
SDK_DK="$(xcrun --sdk driverkit --show-sdk-path)"
IIG_BIN="$(xcrun --sdk driverkit --find iig)"
CLANG_BIN="$(xcrun --sdk driverkit --find clang++)"

BUILD_DIR="$ROOT_DIR/.build"
GEN_DIR="$BUILD_DIR/generated"
OBJ_DIR="$BUILD_DIR/obj"
DEXT_DIR="$REPO_ROOT/dist/driverkit/io.github.makedieorz.sillicon.touchdriver.dext"

rm -rf "$GEN_DIR" "$OBJ_DIR" "$DEXT_DIR"
mkdir -p "$GEN_DIR" "$OBJ_DIR" "$DEXT_DIR"

echo "==> [1/3] Running DriverKit ${DK_VERSION} iig codegen..."
for iig_file in "$ROOT_DIR/Sources/"*.iig; do
  base="$(basename "$iig_file" .iig)"
  "$IIG_BIN" \
    --def "$iig_file" \
    --header "$GEN_DIR/${base}.h" \
    --impl "$GEN_DIR/${base}.iig.cpp" \
    --deployment-target "${DK_VERSION}" \
    -- -isysroot "$SDK_DK" -x c++ -std=gnu++20 -D__IIG=1 \
       -F"$SDK_DK/System/DriverKit/System/Library/Frameworks" \
       -I"$ROOT_DIR/include" -I"$ROOT_DIR/Sources"
done

echo "==> [2/3] Compiling arm64 DriverKit ${DK_VERSION} objects..."
COMMON_FLAGS=(
  -std=gnu++20
  -O2
  -Wall
  -Wextra
  -target "arm64-apple-driverkit${DK_VERSION}"
  -isysroot "$SDK_DK"
  -I"$GEN_DIR"
  -I"$ROOT_DIR/include"
  -I"$ROOT_DIR/Sources"
)

OBJS=()
for src in "$ROOT_DIR/Sources/"*.cpp "$GEN_DIR/"*.iig.cpp; do
  name="$(basename "$src")"
  obj="$OBJ_DIR/${name}.o"
  "$CLANG_BIN" "${COMMON_FLAGS[@]}" -c "$src" -o "$obj"
  OBJS+=("$obj")
done

echo "==> [3/3] Linking io.github.makedieorz.sillicon.touchdriver.dext..."
"$CLANG_BIN" \
  -target "arm64-apple-driverkit${DK_VERSION}" \
  -isysroot "$SDK_DK" \
  -framework DriverKit \
  -framework HIDDriverKit \
  "${OBJS[@]}" \
  -o "$DEXT_DIR/io.github.makedieorz.sillicon.touchdriver"

cp "$ROOT_DIR/Info.plist" "$DEXT_DIR/Info.plist"
chmod +x "$DEXT_DIR/io.github.makedieorz.sillicon.touchdriver"

echo "DriverKit build complete: $DEXT_DIR"
file "$DEXT_DIR/io.github.makedieorz.sillicon.touchdriver"
