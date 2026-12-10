#!/usr/bin/env bash
# build-flatpak.sh — Costruisce il bundle Flatpak di FerrumTerm.
# Uso: ./build-flatpak.sh [versione]
# Requisiti sul runner: flatpak-builder + runtime org.freedesktop.Platform 24.08
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FLATPAK_DIR="${REPO_ROOT}/packaging/flatpak"
MANIFEST="${FLATPAK_DIR}/org.ferrumterm.FerrumTerm.json"
BUILD_DIR="${REPO_ROOT}/build-dir"
REPO_DIR="${REPO_ROOT}/repo"
BUNDLE_OUT="${REPO_ROOT}/org.ferrumterm.FerrumTerm.flatpak"

VERSION="${1:-}"
if [ -z "${VERSION}" ]; then
  VERSION=$(grep -E '^version = ' "${REPO_ROOT}/ferrumterm/Cargo.toml" | head -1 | sed -E 's/^version = "([^"]+)".*/\1/')
fi

echo "=== Build Flatpak FerrumTerm v${VERSION} ==="
echo "Manifest: ${MANIFEST}"
echo "Output bundle: ${BUNDLE_OUT}"

# Pulizia artefatti precedenti.
rm -rf "${BUILD_DIR}" "${REPO_DIR}"
mkdir -p "${BUILD_DIR}" "${REPO_DIR}"

# Build: flatpak-builder --repo=repo --force-clean build-dir manifest.json
flatpak-builder --repo="${REPO_DIR}" --force-clean "${BUILD_DIR}" "${MANIFEST}"

# Bundle: flatpak build-bundle repo output app-id version
flatpak build-bundle "${REPO_DIR}" "${BUNDLE_OUT}" org.ferrumterm.FerrumTerm "${VERSION}"

echo "Bundle Flatpak generato: ${BUNDLE_OUT}"
ls -lh "${BUNDLE_OUT}"
