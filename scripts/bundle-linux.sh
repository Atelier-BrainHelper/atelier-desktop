#!/usr/bin/env bash
#
# Builds the release app and packages it for Linux as an AppImage: one file
# that runs on most distributions, without installing anything.
#
# Output, in `target/bundle/`:
#
#   Atelier-<label>-linux-<arch>.AppImage
#
# Requirements:
#   - `appimagetool` on the PATH, or its path in `APPIMAGETOOL`. The release
#     workflow downloads it; locally, get it from
#     https://github.com/AppImage/appimagetool/releases
#   - the libraries to build the app (see the README).
#
# Build on an OLD distribution (the workflow uses Ubuntu 22.04): a program
# built on an old system runs on newer ones, but not the other way around,
# because of the version of the C library it was linked against.
#
# The app icon is `assets/app-icon/icon-1024.png` (see the README there).
# Without it, a placeholder is used.
#
# Usage, from anywhere in the repository:
#
#   scripts/bundle-linux.sh [label]
#
# `label` only names the file (default: the app's version: Cargo.toml's, or
# `ATELIER_CANDIDATE_VERSION` for a local release candidate, ADR 0043).

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

if [[ "$(uname)" != "Linux" ]]; then
    echo "error: this script only runs on Linux." >&2
    exit 1
fi

step() { printf '\n\033[1m==> %s\033[0m\n' "$1"; }

appimagetool="${APPIMAGETOOL:-appimagetool}"
if ! command -v "${appimagetool}" > /dev/null; then
    echo "error: appimagetool not found (put it on the PATH or set APPIMAGETOOL)." >&2
    exit 1
fi

# The first `version = "…"` line of Cargo.toml is the package's version.
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
version="${ATELIER_CANDIDATE_VERSION:-${version}}"
label="${1:-${version}}"
arch="$(uname -m)" # x86_64 or aarch64

bundle_dir="target/bundle"
appdir="${bundle_dir}/Atelier.AppDir"
appimage="${bundle_dir}/Atelier-${label}-linux-${arch}.AppImage"

step "Building the release binary"
cargo build --release

step "Assembling Atelier.AppDir"
rm -rf "${bundle_dir}"
mkdir -p "${appdir}/usr/bin"
cp target/release/atelier "${appdir}/usr/bin/atelier"
# Debug symbols make the binary much bigger and users never need them.
strip "${appdir}/usr/bin/atelier"

# `AppRun` is what the AppImage runs when it starts: here, the app itself.
ln -s usr/bin/atelier "${appdir}/AppRun"

# The icon sits at the root of the AppDir, named like the `Icon=` line below.
if [[ -f assets/app-icon/icon-1024.png ]]; then
    cp assets/app-icon/icon-1024.png "${appdir}/atelier.png"
else
    echo "note: assets/app-icon/icon-1024.png not found, using a placeholder icon." >&2
    cp assets/icons/app-window.svg "${appdir}/atelier.svg"
fi

# The "desktop entry": how application menus show and launch the app.
cat > "${appdir}/atelier.desktop" << DESKTOP
[Desktop Entry]
Type=Application
Name=Atelier
Comment=Notes, pages and databases, encrypted on your device
Exec=atelier
Icon=atelier
Categories=Office;Utility;
Terminal=false
DESKTOP

step "Creating the AppImage"
# `ARCH` tells appimagetool which architecture the AppImage is for.
# `APPIMAGE_EXTRACT_AND_RUN`: appimagetool is itself an AppImage; this lets
# it run on machines without FUSE (such as the CI's containers).
ARCH="${arch}" APPIMAGE_EXTRACT_AND_RUN=1 "${appimagetool}" "${appdir}" "${appimage}"

step "Done"
ls -lh "${appimage}"
