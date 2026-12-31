#!/bin/bash
# Makes Berth.app and the .dmg it comes in, as the releases have them. It runs on a Mac only.
#
#   tools/package-mac.sh            into target/package/
#
# One program for Apple's processors and Intel's. It is signed without an Apple account (SIGN: another identity), so
# a Mac asks its user before it opens it for the first time.
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
target=${CARGO_TARGET_DIR:-target}
out=target/package
app=$out/mac/Berth.app
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
kinds=(aarch64-apple-darwin x86_64-apple-darwin)

rustup target add "${kinds[@]}"
cargo build --release --locked "${kinds[@]/#/--target=}"

rm -rf "$out/mac" "$out"/*.dmg
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/berth" "$target/${kinds[0]}/release/berth" "$target/${kinds[1]}/release/berth"
sed "s/@VERSION@/$version/" assets/desktop/Info.plist > "$app/Contents/Info.plist"
cp assets/desktop/berth.icns LICENSE NOTICE "$app/Contents/Resources/"
cp assets/fonts/LICENSE.txt "$app/Contents/Resources/fonts-license.txt"
cp assets/icons/LICENSE.txt "$app/Contents/Resources/icons-license.txt"
plutil -lint "$app/Contents/Info.plist"
codesign --force --options runtime --sign "${SIGN:--}" "$app"
codesign --verify --strict --verbose=2 "$app"

# In its window the program lies beside the folder it is to be dragged into.
ln -s /Applications "$out/mac/Applications"
hdiutil create -quiet -fs HFS+ -format UDZO -volname Berth -srcfolder "$out/mac" "$out/Berth-$version.dmg"
ls -l "$out"/*.dmg
