#!/usr/bin/env bash
set -euo pipefail

APP_BUNDLE="${1:-}"
if [[ -z "$APP_BUNDLE" || ! -d "$APP_BUNDLE" ]]; then
  echo "Usage: $0 <path/to/GestureGear.app>" >&2
  exit 2
fi

_CLI_IDENTITY="${CODESIGN_IDENTITY:-}"
if [[ -f ".env.signing" ]]; then
  # shellcheck disable=SC1091
  source ".env.signing"
fi
IDENTITY="${_CLI_IDENTITY:-${CODESIGN_IDENTITY:-}}"
if [[ -z "$IDENTITY" ]]; then
  IDENTITY="$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -n 1 || true)"
fi
IDENTITY="${IDENTITY:--}"

if [[ "$IDENTITY" == "-" ]]; then
  echo "==> Signing ${APP_BUNDLE} (ad-hoc)..."
  codesign --force --deep --sign - "$APP_BUNDLE"
  codesign --verify --deep --strict "$APP_BUNDLE"
else
  echo "==> Signing ${APP_BUNDLE} with Developer ID (Hardened Runtime): ${IDENTITY}"
  ENTITLEMENTS_ARGS=()
  if [[ -f "macos/entitlements.plist" ]]; then
    ENTITLEMENTS_ARGS=(--entitlements "macos/entitlements.plist")
  fi
  codesign --force --options runtime --timestamp ${ENTITLEMENTS_ARGS[@]+"${ENTITLEMENTS_ARGS[@]}"} --sign "$IDENTITY" "$APP_BUNDLE"
  codesign --verify --deep --strict --verbose=2 "$APP_BUNDLE"
fi
