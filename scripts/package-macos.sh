#!/usr/bin/env bash
# Builds the macOS download into dist/: a .dmg whose app runs on both Apple
# silicon and Intel Macs. The app is signed "ad hoc", not notarised by Apple.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0
targets=(aarch64-apple-darwin x86_64-apple-darwin)
rustup target add "${targets[@]}"
for t in "${targets[@]}"; do
  cargo build --release --locked -p amrpdf-gui -p amrpdf-cli --target "$t"
done
out=${CARGO_TARGET_DIR:-target}
stage=dist/dmg
app="$stage/Amr's PDF Editor.app"
rm -rf "$stage"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for b in amrpdf-app amrpdf; do
  lipo -create "$out/${targets[0]}/release/$b" "$out/${targets[1]}/release/$b" -output "$app/Contents/MacOS/$b"
  strip -x "$app/Contents/MacOS/$b"
done

icons=dist/logo.iconset
rm -rf "$icons"; mkdir -p "$icons"
for s in 16 32 128 256; do
  sips -z $s $s crates/amrpdf-gui/assets/logo.png --out "$icons/icon_${s}x${s}.png" >/dev/null
done
cp "$icons/icon_32x32.png" "$icons/icon_16x16@2x.png"
cp "$icons/icon_256x256.png" "$icons/icon_128x128@2x.png"
iconutil -c icns "$icons" -o "$app/Contents/Resources/logo.icns"
rm -rf "$icons"

sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
pwsh -NoProfile -File scripts/licenses.ps1 -Target aarch64-apple-darwin -Out "$app/Contents/Resources/licenses"
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

ln -s /Applications "$stage/Applications"
cp packaging/macos/README.txt "$stage/Read me first.txt"
dmg=dist/AmrsPDFEditor-$version-macos.dmg
rm -f "$dmg"
hdiutil create -volname "Amr's PDF Editor" -srcfolder "$stage" -format UDZO -ov "$dmg"
ls -l "$dmg"
