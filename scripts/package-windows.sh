#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RAW_VERSION="${SILLICON_VERSION:-0.1.0}"
VERSION="${RAW_VERSION#v}"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"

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

echo "==> [1/4] Building Windows x86_64 GUI & CLI binaries..."
RUSTFLAGS="-C link-arg=-static-libgcc" cargo ${CARGO_MIRROR_ARGS[@]+"${CARGO_MIRROR_ARGS[@]}"} build \
  --release --target x86_64-pc-windows-gnu -p sillicon-console --bins

WIN_DIST="$ROOT_DIR/dist/windows/Sillicon-Windows-x64"
rm -rf "$WIN_DIST"
mkdir -p "$WIN_DIST"

cp "$ROOT_DIR/target/x86_64-pc-windows-gnu/release/sillicon.exe" "$WIN_DIST/Sillicon.exe"
cp "$ROOT_DIR/target/x86_64-pc-windows-gnu/release/sillicon-cli.exe" "$WIN_DIST/sillicon-cli.exe"
cp "$ROOT_DIR/LICENSE" "$WIN_DIST/LICENSE"

echo "==> [2/4] Auditing PE DLL imports & bundling any MinGW runtime DLLs if needed..."
DLL_IMPORTS="$(x86_64-w64-mingw32-objdump -p "$WIN_DIST/Sillicon.exe" | grep 'DLL Name:' | awk '{print $3}' || true)"
echo "$DLL_IMPORTS"

# Bundle GCC-runtime-exception / MIT winpthreads DLLs ONLY if referenced
GCC_SYSROOT_BIN="$(dirname "$(which x86_64-w64-mingw32-gcc)")/../x86_64-w64-mingw32/bin"
for dll in libwinpthread-1.dll libgcc_s_seh-1.dll libstdc++-6.dll; do
  if echo "$DLL_IMPORTS" | grep -qi "^${dll}$"; then
    FOUND_DLL="$(find /opt/homebrew/Cellar/mingw-w64 -name "$dll" 2>/dev/null | head -n1 || true)"
    if [[ -n "$FOUND_DLL" ]]; then
      cp "$FOUND_DLL" "$WIN_DIST/$dll"
      echo "Bundled runtime DLL: $dll"
    fi
  fi
done

echo "==> [3/4] Writing Windows installer & documentation..."
cat > "$WIN_DIST/Install-Sillicon.ps1" <<'PS1'
$ErrorActionPreference = "Stop"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Sillicon"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -Path (Join-Path $PSScriptRoot "*") -Destination $InstallDir -Recurse -Force

$WshShell = New-Object -ComObject WScript.Shell
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Sillicon.lnk"
$Shortcut = $WshShell.CreateShortcut($StartMenu)
$Shortcut.TargetPath = Join-Path $InstallDir "Sillicon.exe"
$Shortcut.WorkingDirectory = $InstallDir
$Shortcut.Description = "Sillicon Remote macOS Coherence Studio"
$Shortcut.Save()

Write-Host "Installed Sillicon to $InstallDir and created Start Menu shortcut."
PS1

cat > "$WIN_DIST/Uninstall-Sillicon.ps1" <<'PS1'
$ErrorActionPreference = "SilentlyContinue"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Sillicon"
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Sillicon.lnk"
Remove-Item -Force $StartMenu
Remove-Item -Recurse -Force $InstallDir
Write-Host "Uninstalled Sillicon cleanly."
PS1

cat > "$WIN_DIST/README-Windows.md" <<'MD'
# Sillicon for Windows (x86_64)

1. Double-click `Sillicon.exe` directly (portable), or right-click `Install-Sillicon.ps1` -> **Run with PowerShell** to install to `%LOCALAPPDATA%\Programs\Sillicon` with a Start Menu shortcut.
2. Run `Sillicon.exe --self-test` or `sillicon-cli.exe probe-hw` in PowerShell / Windows Terminal to inspect your GPU's DXGI vendor & `HEVC 4:4:4` vs `4:2:0` auto-negotiation status.
MD

echo "==> [4/4] Packaging Windows distribution archive..."
ZIP_NAME="Sillicon_v${VERSION}_Windows_x64.zip"
ZIP_OUT="$ROOT_DIR/dist/${ZIP_NAME}"
rm -f "$ZIP_OUT" "${ZIP_OUT}.sha256"
(cd "$ROOT_DIR/dist/windows" && zip -qr "$ZIP_OUT" "Sillicon-Windows-x64")
(cd "$ROOT_DIR/dist" && shasum -a 256 "${ZIP_NAME}" > "${ZIP_NAME}.sha256")

echo "Windows x64 packaging complete:"
ls -lh "$ZIP_OUT" "${ZIP_OUT}.sha256"
file "$WIN_DIST/Sillicon.exe"
