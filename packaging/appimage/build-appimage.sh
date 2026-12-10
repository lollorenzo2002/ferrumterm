#!/usr/bin/env bash
# build-appimage.sh — Costruisce FerrumTerm-<ver>-x86_64.AppImage dall'AppDir.
# Uso: ./build-appimage.sh [versione]
# La versione, se omessa, viene letta da ferrumterm/Cargo.toml.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APPDIR="${REPO_ROOT}/AppDir"
APPDIR_SRC="${REPO_SOURCE_DIR:-${REPO_ROOT}/packaging/appimage/AppDir}"

VERSION="${1:-}"
if [ -z "${VERSION}" ]; then
  VERSION=$(grep -E '^version = ' "${REPO_ROOT}/ferrumterm/Cargo.toml" | head -1 | sed -E 's/^version = "([^"]+)".*/\1/')
fi

APP_IMAGE_OUT="${REPO_ROOT}/FerrumTerm-${VERSION}-x86_64.AppImage"

echo "=== Build AppImage FerrumTerm v${VERSION} ==="
echo "AppDir: ${APPDIR_SRC}"
echo "Output: ${APP_IMAGE_OUT}"

# Copia l'AppDir in una working directory pulita.
rm -rf "${APPDIR}"
cp -a "${APPDIR_SRC}" "${APPDIR}"

# In CI, il binario reale viene copiato prima di questo script:
#   install -m 0755 target/release/ferrumterm "${APPDIR}/usr/bin/ferrumterm"
if [ ! -x "${APPDIR}/usr/bin/ferrumterm" ] || head -1 "${APPDIR}/usr/bin/ferrumterm" | grep -q "placeholder"; then
  echo "::warning::Binario placeholder rilevato in ${APPDIR}/usr/bin/ferrumterm. In CI copiare target/release/ferrumterm prima di lanciare questo script."
fi

# Strumenti richiesti: linuxdeploy + appimagetool (già presenti sul runner CI).
# linuxdeploy raggruppa le dipendenze; appimagetool crea il .AppImage finale.
if command -v linuxdeploy >/dev/null 2>&1; then
  linuxdeploy --appdir "${APPDIR}" \
    --desktop-file "${APPDIR}/usr/share/applications/ferrumterm.desktop" \
    --icon-file "${APPDIR}/usr/share/icons/hicolor/256x256/apps/ferrumterm.png" \
    --output appdir
else
  echo "::error::linuxdeploy non trovato. Installarlo sul runner (es. scaricare linuxdeploy-x86_64.AppImage)." >&2
  exit 1
fi

if command -v appimagetool >/dev/null 2>&1; then
  appimagetool "${APPDIR}" "${APP_IMAGE_OUT}"
else
  echo "::error::appimagetool non trovato. Installarlo sul runner." >&2
  exit 1
fi

echo "AppImage generato: ${APP_IMAGE_OUT}"
ls -lh "${APP_IMAGE_OUT}"
