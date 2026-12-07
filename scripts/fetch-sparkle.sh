#!/usr/bin/env bash
# Copyright (c) 2026 MakeDieOrz.
# SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SPARKLE_VERSION="2.10.1"
SPARKLE_URL="https://github.com/sparkle-project/Sparkle/releases/download/${SPARKLE_VERSION}/Sparkle-${SPARKLE_VERSION}.tar.xz"
SPARKLE_SHA256="1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27"

CACHE_DIR="$ROOT_DIR/.cache/sparkle/${SPARKLE_VERSION}"
CACHED_FW="${CACHE_DIR}/Sparkle.framework"

verify_sparkle_framework() {
  local fw_path="$1"
  local bin_path="${fw_path}/Versions/B/Sparkle"
  local plist_path="${fw_path}/Versions/B/Resources/Info.plist"
  if [[ ! -f "$bin_path" || ! -f "$plist_path" ]]; then
    return 1
  fi
  local ver
  ver="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist_path" 2>/dev/null || true)"
  if [[ "$ver" != "$SPARKLE_VERSION" ]]; then
    return 1
  fi
  local archs
  archs="$(lipo -archs "$bin_path" 2>/dev/null || true)"
  [[ "$archs" == *arm64* && "$archs" == *x86_64* ]]
}

if [[ -n "${SILLICON_SPARKLE_FRAMEWORK:-}" ]]; then
  if verify_sparkle_framework "$SILLICON_SPARKLE_FRAMEWORK"; then
    printf '%s\n' "$SILLICON_SPARKLE_FRAMEWORK"
    exit 0
  fi
  echo "error: SILLICON_SPARKLE_FRAMEWORK='${SILLICON_SPARKLE_FRAMEWORK}' is not a valid Universal Sparkle ${SPARKLE_VERSION} framework." >&2
  exit 1
fi

if verify_sparkle_framework "$CACHED_FW"; then
  printf '%s\n' "$CACHED_FW"
  exit 0
fi

DEFAULT_OFFLINE=1
if [[ "${CI:-false}" == "true" ]]; then
  DEFAULT_OFFLINE=0
fi

if [[ "${SILLICON_OFFLINE:-${DEFAULT_OFFLINE}}" == "1" ]]; then
  LOCAL_MACOVER_FW="/Applications/MacOver.app/Contents/Frameworks/Sparkle.framework"
  if verify_sparkle_framework "$LOCAL_MACOVER_FW"; then
    mkdir -p "$CACHE_DIR"
    rm -rf "${CACHED_FW}.tmp"
    ditto "$LOCAL_MACOVER_FW" "${CACHED_FW}.tmp"
    rm -rf "$CACHED_FW"
    mv "${CACHED_FW}.tmp" "$CACHED_FW"
    if verify_sparkle_framework "$CACHED_FW"; then
      printf '%s\n' "$CACHED_FW"
      exit 0
    fi
  fi
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/sillicon-sparkle.XXXXXX")"
cleanup() {
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

TARBALL="${TMP_DIR}/Sparkle-${SPARKLE_VERSION}.tar.xz"
echo "==> Downloading Sparkle ${SPARKLE_VERSION}..." >&2
curl -fsSL --retry 3 "$SPARKLE_URL" -o "$TARBALL"

ACTUAL_SHA256="$(shasum -a 256 "$TARBALL" | awk '{print $1}')"
if [[ "$ACTUAL_SHA256" != "$SPARKLE_SHA256" ]]; then
  echo "error: Sparkle ${SPARKLE_VERSION} SHA-256 mismatch (expected ${SPARKLE_SHA256}, got ${ACTUAL_SHA256})" >&2
  exit 1
fi

EXTRACT_DIR="${TMP_DIR}/extract"
mkdir -p "$EXTRACT_DIR"
tar -xJf "$TARBALL" -C "$EXTRACT_DIR"

EXTRACTED_FW="${EXTRACT_DIR}/Sparkle.framework"
if ! verify_sparkle_framework "$EXTRACTED_FW"; then
  echo "error: Extracted Sparkle.framework failed Universal ${SPARKLE_VERSION} verification." >&2
  exit 1
fi

mkdir -p "$CACHE_DIR"
rm -rf "${CACHED_FW}.tmp"
ditto "$EXTRACTED_FW" "${CACHED_FW}.tmp"
rm -rf "$CACHED_FW"
mv "${CACHED_FW}.tmp" "$CACHED_FW"

if ! verify_sparkle_framework "$CACHED_FW"; then
  echo "error: Cached Sparkle.framework verification failed at ${CACHED_FW}" >&2
  exit 1
fi

printf '%s\n' "$CACHED_FW"
