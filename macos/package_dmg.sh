#!/usr/bin/env bash
set -euo pipefail

RAW_ARCH="${1:-}"
RAW_VERSION="${2:-0.1.0}"
ICON_PATH="${3:-}"

_CLI_IDENTITY="${CODESIGN_IDENTITY:-}"
_CLI_NOTARY_PROFILE="${NOTARY_PROFILE:-}"
if [[ -f ".env.signing" ]]; then
  # shellcheck disable=SC1091
  source ".env.signing"
fi
CODESIGN_IDENTITY="${_CLI_IDENTITY:-${CODESIGN_IDENTITY:-}}"
if [[ -z "$CODESIGN_IDENTITY" ]]; then
  CODESIGN_IDENTITY="$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -n 1 || true)"
fi
CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"
NOTARY_PROFILE="${_CLI_NOTARY_PROFILE:-${NOTARY_PROFILE:-}}"

if [[ -z "$RAW_ARCH" ]]; then
  echo "Usage: $0 <arm64|x64|universal> [version] [icon_icns_path]" >&2
  exit 2
fi

case "$RAW_ARCH" in
  arm64|aarch64)
    RUST_TARGETS=("aarch64-apple-darwin")
    ARCH_LABEL="arm64"
    EXPECTED_MACHO_ARCH="arm64"
    ;;
  x64|amd64|x86_64)
    RUST_TARGETS=("x86_64-apple-darwin")
    ARCH_LABEL="x64"
    EXPECTED_MACHO_ARCH="x86_64"
    ;;
  universal)
    RUST_TARGETS=("aarch64-apple-darwin" "x86_64-apple-darwin")
    ARCH_LABEL="universal"
    EXPECTED_MACHO_ARCH="x86_64 arm64"
    ;;
  *)
    echo "Unsupported macOS architecture: $RAW_ARCH" >&2
    exit 2
    ;;
esac

VERSION="${RAW_VERSION#v}"
OUT_DIR="dist"
DMG_NAME="GestureGear_${VERSION}_darwin_${ARCH_LABEL}.dmg"
DMG_PATH="${OUT_DIR}/${DMG_NAME}"

TARGET_DIR="$(cargo metadata --no-deps --format-version 1 2>/dev/null | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
if [[ -z "$TARGET_DIR" ]]; then
  TARGET_DIR="target"
fi

mkdir -p "$OUT_DIR"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/gesturegear-dmg-${ARCH_LABEL}-XXXXXX")"
cleanup() {
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

STAGE_DIR="${WORK_DIR}/stage"
APP_BUNDLE="${STAGE_DIR}/GestureGear.app"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources"

# shellcheck disable=SC2206
EXTRA_CARGO_ARGS=(${CARGO_ARGS:-})

BUILT_BINS=()
for rt in "${RUST_TARGETS[@]}"; do
  echo "==> Building GestureGear binary (${rt}, v${VERSION})..."
  cargo ${EXTRA_CARGO_ARGS[@]+"${EXTRA_CARGO_ARGS[@]}"} build --release --target "$rt"
  BUILT_BINS+=("${TARGET_DIR}/${rt}/release/gesturegear")
done

if [[ "${#BUILT_BINS[@]}" -eq 1 ]]; then
  cp "${BUILT_BINS[0]}" "${APP_BUNDLE}/Contents/MacOS/gesturegear"
else
  lipo -create "${BUILT_BINS[@]}" -output "${APP_BUNDLE}/Contents/MacOS/gesturegear"
fi
chmod 755 "${APP_BUNDLE}/Contents/MacOS/gesturegear"

ACTUAL_ARCH="$(lipo -archs "${APP_BUNDLE}/Contents/MacOS/gesturegear")"
if [[ "$ARCH_LABEL" != "universal" && "$ACTUAL_ARCH" != "$EXPECTED_MACHO_ARCH" ]]; then
  echo "Architecture mismatch: expected ${EXPECTED_MACHO_ARCH}, got ${ACTUAL_ARCH}" >&2
  exit 1
fi

cp macos/Info.plist "${APP_BUNDLE}/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString ${VERSION}" "${APP_BUNDLE}/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion ${VERSION}" "${APP_BUNDLE}/Contents/Info.plist"

if [[ -n "$ICON_PATH" && -f "$ICON_PATH" ]]; then
  cp "$ICON_PATH" "${APP_BUNDLE}/Contents/Resources/AppIcon.icns"
elif [[ -f "docs/images/logo.png" ]]; then
  ICONSET_DIR="${WORK_DIR}/AppIcon.iconset"
  mkdir -p "$ICONSET_DIR"
  sips -z 16 16     docs/images/logo.png --out "$ICONSET_DIR/icon_16x16.png" >/dev/null 2>&1
  sips -z 32 32     docs/images/logo.png --out "$ICONSET_DIR/icon_16x16@2x.png" >/dev/null 2>&1
  sips -z 32 32     docs/images/logo.png --out "$ICONSET_DIR/icon_32x32.png" >/dev/null 2>&1
  sips -z 64 64     docs/images/logo.png --out "$ICONSET_DIR/icon_32x32@2x.png" >/dev/null 2>&1
  sips -z 128 128   docs/images/logo.png --out "$ICONSET_DIR/icon_128x128.png" >/dev/null 2>&1
  sips -z 256 256   docs/images/logo.png --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null 2>&1
  sips -z 256 256   docs/images/logo.png --out "$ICONSET_DIR/icon_256x256.png" >/dev/null 2>&1
  sips -z 512 512   docs/images/logo.png --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null 2>&1
  sips -z 512 512   docs/images/logo.png --out "$ICONSET_DIR/icon_512x512.png" >/dev/null 2>&1
  sips -z 1024 1024 docs/images/logo.png --out "$ICONSET_DIR/icon_512x512@2x.png" >/dev/null 2>&1
  iconutil -c icns "$ICONSET_DIR" -o "${APP_BUNDLE}/Contents/Resources/AppIcon.icns" >/dev/null 2>&1 || true
fi

CODESIGN_IDENTITY="$CODESIGN_IDENTITY" bash macos/sign_app.sh "$APP_BUNDLE"

# 创建 /Applications 快捷软链，支持打开 DMG 后直接拖拽安装
ln -s /Applications "${STAGE_DIR}/Applications"

echo "==> Packaging ${DMG_PATH}..."
rm -f "$DMG_PATH"
for attempt in 1 2 3; do
  if hdiutil create -volname "GestureGear" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_PATH" >/dev/null; then
    break
  fi
  if [[ "$attempt" -eq 3 ]]; then
    echo "hdiutil create failed after 3 attempts" >&2
    exit 1
  fi
  sleep 2
done

if [[ "$CODESIGN_IDENTITY" != "-" ]]; then
  echo "==> Signing ${DMG_PATH}..."
  codesign --force --timestamp --sign "$CODESIGN_IDENTITY" "$DMG_PATH"
  codesign --verify --verbose=2 "$DMG_PATH"

  if [[ "${SKIP_NOTARIZE:-0}" != "1" ]]; then
    if [[ -n "$NOTARY_PROFILE" ]]; then
      echo "==> Submitting ${DMG_NAME} for Apple Notarization (profile: ${NOTARY_PROFILE})..."
      NOTARY_OUT="$(xcrun notarytool submit "$DMG_PATH" \
        --keychain-profile "$NOTARY_PROFILE" \
        --wait 2>&1)" || true
      echo "$NOTARY_OUT"
      if ! echo "$NOTARY_OUT" | grep -q "status: Accepted"; then
        SUB_ID="$(echo "$NOTARY_OUT" | sed -n 's/.*id: \([0-9a-fA-F-]*\).*/\1/p' | head -n 1)"
        if [[ -n "$SUB_ID" ]]; then
          echo "==> Fetching Apple Notarization failure log (${SUB_ID})..."
          xcrun notarytool log "$SUB_ID" --keychain-profile "$NOTARY_PROFILE" || true
        fi
        echo "Apple Notarization did not succeed." >&2
        exit 1
      fi
      echo "==> Stapling notarization ticket to ${DMG_PATH}..."
      xcrun stapler staple "$DMG_PATH"
      xcrun stapler validate "$DMG_PATH"
    elif [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
      echo "==> Submitting ${DMG_NAME} for Apple Notarization (Apple ID: ${APPLE_ID}, Team: ${APPLE_TEAM_ID})..."
      NOTARY_OUT="$(xcrun notarytool submit "$DMG_PATH" \
        --apple-id "$APPLE_ID" \
        --team-id "$APPLE_TEAM_ID" \
        --password "$APPLE_APP_PASSWORD" \
        --wait 2>&1)" || true
      echo "$NOTARY_OUT"
      if ! echo "$NOTARY_OUT" | grep -q "status: Accepted"; then
        SUB_ID="$(echo "$NOTARY_OUT" | sed -n 's/.*id: \([0-9a-fA-F-]*\).*/\1/p' | head -n 1)"
        if [[ -n "$SUB_ID" ]]; then
          echo "==> Fetching Apple Notarization failure log (${SUB_ID})..."
          xcrun notarytool log "$SUB_ID" \
            --apple-id "$APPLE_ID" \
            --team-id "$APPLE_TEAM_ID" \
            --password "$APPLE_APP_PASSWORD" || true
        fi
        echo "Apple Notarization did not succeed." >&2
        exit 1
      fi
      echo "==> Stapling notarization ticket to ${DMG_PATH}..."
      xcrun stapler staple "$DMG_PATH"
      xcrun stapler validate "$DMG_PATH"
    else
      echo "==> Skipping Apple Notarization (configure NOTARY_PROFILE or APPLE_ID/APPLE_TEAM_ID/APPLE_APP_PASSWORD to enable)"
    fi
  fi
fi

echo "==> Created ${DMG_PATH} ($(du -h "$DMG_PATH" | awk '{print $1}'))"
