#!/usr/bin/env bash
# sync-version.sh — Single source of truth: legge version da ferrumterm/Cargo.toml
# e la riversa in tutti i file di packaging.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CARGO_TOML="${REPO_ROOT}/ferrumterm/Cargo.toml"

# Estrae version dalla riga `version = "x.y.z"` della sezione [package].
VERSION=$(grep -E '^version = ' "${CARGO_TOML}" | head -1 | sed -E 's/^version = "([^"]+)".*/\1/')
if [ -z "${VERSION}" ]; then
  echo "::error::Impossibile estrarre la versione da ${CARGO_TOML}" >&2
  exit 1
fi

echo "Versione single source of truth (Cargo.toml): ${VERSION}"

# --- packaging/debian/DEBIAN/control: Version: <ver> ---
DEBIAN_CONTROL="${REPO_ROOT}/packaging/debian/DEBIAN/control"
sed -i "s/^Version: .*/Version: ${VERSION}/" "${DEBIAN_CONTROL}"

# --- packaging/arch/PKGBUILD: pkgver=<ver> ---
ARCH_PKGBUILD="${REPO_ROOT}/packaging/arch/PKGBUILD"
sed -i "s/^pkgver=.*/pkgver=${VERSION}/" "${ARCH_PKGBUILD}"

# --- packaging/rpm/ferrumterm.spec: %changelog versione <ver>-1 ---
RPM_SPEC="${REPO_ROOT}/packaging/rpm/ferrumterm.spec"
# Sostituisce la riga del changelog (data mantenuta, versione aggiornata).
sed -i -E "s/(\* .* FerrumTerm DevOps <devops@ferrumterm\.local> )[0-9]+\.[0-9]+\.[0-9]+-1/\1${VERSION}-1/" "${RPM_SPEC}"

# --- packaging/flatpak/org.ferrumterm.FerrumTerm.json: campo version ---
FLATPAK_MANIFEST="${REPO_ROOT}/packaging/flatpak/org.ferrumterm.FerrumTerm.json"
if [ -f "${FLATPAK_MANIFEST}" ]; then
  sed -i -E "s/(\"version\" *: *\")[0-9]+\.[0-9]+\.[0-9]+(\")/\1${VERSION}\2/" "${FLATPAK_MANIFEST}"
fi

# --- packaging/windows/msi/Product.wxs: Version="<ver>" ---
MSI_WXS="${REPO_ROOT}/packaging/windows/msi/Product.wxs"
if [ -f "${MSI_WXS}" ]; then
  sed -i -E 's/Version="[0-9]+\.[0-9]+\.[0-9]+"/Version="'"${VERSION}"'"/' "${MSI_WXS}"
fi

echo "Versioni allineate a ${VERSION} in debian/control, PKGBUILD, ferrumterm.spec, flatpak manifest, Product.wxs."
