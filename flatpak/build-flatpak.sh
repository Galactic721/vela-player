#!/usr/bin/env bash
set -euo pipefail

# Builds the Vela Flatpak bundle and OSTree repository locally.
# Prerequisites: flatpak, flatpak-builder, org.gnome.Platform//49, org.gnome.Sdk//49,
#                org.freedesktop.Sdk.Extension.rust-stable//25.08

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="${ROOT_DIR}/flatpak/io.github.Galactic721.Vela.yml"
BUILD_DIR="${ROOT_DIR}/build-flatpak"
REPO_DIR="${ROOT_DIR}/flatpak-repo"
BUNDLE_PATH="${ROOT_DIR}/vela-x86_64.flatpak"

echo "==> Building Vela Flatpak OSTree repository"
flatpak-builder --force-clean --user --repo="${REPO_DIR}" "${BUILD_DIR}" "${MANIFEST}"

echo "==> Exporting single-file .flatpak bundle"
flatpak build-bundle "${REPO_DIR}" "${BUNDLE_PATH}" io.github.Galactic721.Vela

echo "==> Done!"
echo "    Bundle : ${BUNDLE_PATH}"
echo "    Install: flatpak install --user ${BUNDLE_PATH}"
