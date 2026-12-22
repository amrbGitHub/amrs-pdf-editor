#!/usr/bin/env bash
# Builds the Linux downloads into dist/: a .deb package and a portable .tar.gz.
# Needs dpkg-deb and PowerShell (pwsh), which collects the license texts.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=x86_64-unknown-linux-gnu
cargo build --release --locked -p amrpdf-gui -p amrpdf-cli
bin=${CARGO_TARGET_DIR:-target}/release
base=AmrsPDFEditor-$version-linux-x64
mkdir -p dist
rm -rf "dist/$base" dist/deb

# Portable folder
mkdir -p "dist/$base/models"
install -m755 -s "$bin/amrpdf-app" "$bin/amrpdf" "dist/$base/"
cp packaging/linux/README.txt "dist/$base/"
cp packaging/models-readme.txt "dist/$base/models/README.txt"
pwsh -NoProfile -File scripts/licenses.ps1 -Target $target -Out "dist/$base/licenses"
tar -C dist -czf "dist/$base-portable.tar.gz" --owner=0 --group=0 "$base"

# Package for Debian, Ubuntu, Mint and relatives
d=dist/deb
install -Dm755 -t "$d/usr/bin" "dist/$base/amrpdf-app" "dist/$base/amrpdf"
install -Dm644 packaging/linux/amrpdf.desktop "$d/usr/share/applications/amrpdf.desktop"
install -Dm644 crates/amrpdf-gui/assets/logo.png "$d/usr/share/icons/hicolor/256x256/apps/amrpdf.png"
install -Dm644 -t "$d/usr/share/doc/amrpdf/licenses" "dist/$base/licenses/"*
install -Dm644 LICENSE "$d/usr/share/doc/amrpdf/copyright"
mkdir -p "$d/DEBIAN"
cat > "$d/DEBIAN/control" <<CONTROL
Package: amrpdf
Version: $version
Section: text
Priority: optional
Architecture: amd64
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libwayland-client0, libegl1, libgl1
Recommends: xdg-desktop-portal, mesa-vulkan-drivers
Maintainer: Amr Belbeisi <amrbGitHub@users.noreply.github.com>
Homepage: https://github.com/amrbGitHub/amrs-pdf-editor
Description: Private, offline PDF editor
 Redact, sign, fill, OCR, crop, merge and protect PDFs without uploading them.
 Includes the amrpdf command-line tool.
CONTROL
dpkg-deb --build --root-owner-group "$d" "dist/$base.deb"
ls -l dist/*.deb dist/*.tar.gz
