#!/bin/bash
# Build HallJoy.app for Apple Silicon and Intel and put it into
# build/HallJoy-macOS.dmg. Runs on a Mac: bash tools/build_macos.sh
# The app gets a local (ad hoc) signature, and macOS blocks its first start.
# Members of the Apple Developer Program can sign and notarize it instead:
#   xcrun notarytool store-credentials halljoy
#   HALLJOY_SIGN_IDENTITY='Developer ID Application: Name (TEAMID)' \
#   HALLJOY_NOTARY_PROFILE=halljoy bash tools/build_macos.sh
set -euo pipefail
cd "$(dirname "$0")/.."
fail() { echo "HallJoy for macOS was not built. $1" >&2; exit 1; }

[ "$(uname)" = Darwin ] || fail 'Run this script on a Mac.'
xcode-select -p >/dev/null 2>&1 || fail 'Install the Apple tools first: xcode-select --install'
command -v rustup >/dev/null || fail 'Install Rust first: https://rustup.rs'
command -v cargo >/dev/null || fail 'Open a new Terminal window, so that it finds cargo.'
python3 -c 'import tomllib' 2>/dev/null || fail 'Python 3.11 or newer is required: brew install python'

export MACOSX_DEPLOYMENT_TARGET=12.0
export CARGO_TARGET_DIR="$PWD/build/obj/HallJoyMac"
# The list of licenses reads the libraries of every system.
cargo fetch --locked --manifest-path src/HallJoyMac/Cargo.toml
rustup target add aarch64-apple-darwin x86_64-apple-darwin
for cpu in aarch64 x86_64; do
    cargo build --locked --release --target "$cpu-apple-darwin" --manifest-path src/HallJoyMac/Cargo.toml
    python3 tools/check_shared_app.py --macos "$CARGO_TARGET_DIR/$cpu-apple-darwin/release/HallJoy.d"
done
archive="$PWD/build/packages/HallJoy-macOS-universal.zip"
python3 tools/package_macos.py --output "$archive" \
    --arm64 "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/HallJoy" \
    --intel "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/HallJoy"

work=$(mktemp -d "${TMPDIR:-/tmp}/halljoy-dmg-XXXXXX")
device=''
cleanup() {
    [ -z "$device" ] || hdiutil detach "$device" -force >/dev/null 2>&1 || :
    rm -rf "$work"
}
trap cleanup EXIT

stage="$work/stage"
mkdir -p "$stage/.background"
ditto -x -k "$archive" "$stage"
app="$stage/HallJoy.app"
identity=${HALLJOY_SIGN_IDENTITY:-}
if [ -n "$identity" ]; then
    codesign --force --options runtime --timestamp --sign "$identity" "$app"
else
    codesign --force --sign - "$app"
    # A signed and notarized app opens without this.
    cp "src/HallJoyMac/resources/How to open.txt" "$stage/How to open.txt"
fi
codesign --verify --strict "$app"
lipo "$app/Contents/MacOS/HallJoy" -verify_arch arm64 x86_64
"$app/Contents/MacOS/HallJoy" --version
"$app/Contents/MacOS/HallJoy" --halljoy-require-full-catalog

# The window of the disk image: the app, an arrow and the Applications folder.
ln -s /Applications "$stage/Applications"
images=src/HallJoyMac/resources
tiffutil -cathidpicheck "$images/dmg-window.png" "$images/dmg-window@2x.png" \
    -out "$stage/.background/window.tiff" >/dev/null
size=$(( $(du -sm "$stage" | cut -f1) + 20 ))
hdiutil create -quiet -volname HallJoy -srcfolder "$stage" -fs HFS+ -format UDRW -size "${size}m" "$work/edit.dmg"
attached=$(hdiutil attach "$work/edit.dmg" -readwrite -noverify -noautoopen)
device=$(echo "$attached" | awk 'NR == 1 { print $1 }')
volume=$(echo "$attached" | sed -n 's|.*\(/Volumes/.*\)$|\1|p' | tail -1)
[ -n "$device" ] && [ -d "$volume/HallJoy.app" ] || fail 'The disk image could not be opened.'
# Finder saves the layout. macOS may ask once to let Terminal control Finder.
# Without this step the image still works, it only looks plain.
osascript - "$(basename "$volume")" <<'END' || echo 'Warning: Finder did not save the window layout.' >&2
on run argv
    with timeout of 60 seconds
        tell application "Finder"
            tell disk (item 1 of argv)
                open
                set current view of container window to icon view
                set toolbar visible of container window to false
                set statusbar visible of container window to false
                set the bounds of container window to {200, 120, 860, 588}
                set options to the icon view options of container window
                set arrangement of options to not arranged
                set icon size of options to 104
                set text size of options to 13
                set background picture of options to file ".background:window.tiff"
                set position of item "HallJoy.app" of container window to {170, 190}
                set position of item "Applications" of container window to {490, 190}
                if exists item "How to open.txt" of container window then set position of item "How to open.txt" of container window to {330, 330}
                update without registering applications
                delay 2
                close
            end tell
        end tell
    end timeout
end run
END
sync
for try in 1 2 3 4 5; do
    if hdiutil detach "$device" >/dev/null 2>&1; then device=''; break; fi
    sleep 2
done
[ -z "$device" ] || fail 'The disk image is still in use.'
hdiutil convert -quiet "$work/edit.dmg" -format UDZO -imagekey zlib-level=9 -o "$work/HallJoy-macOS.dmg"
hdiutil verify -quiet "$work/HallJoy-macOS.dmg"
if [ -n "$identity" ]; then
    codesign --timestamp --sign "$identity" "$work/HallJoy-macOS.dmg"
    if [ -n "${HALLJOY_NOTARY_PROFILE:-}" ]; then
        xcrun notarytool submit "$work/HallJoy-macOS.dmg" --keychain-profile "$HALLJOY_NOTARY_PROFILE" --wait
        xcrun stapler staple "$work/HallJoy-macOS.dmg"
    else
        echo 'Warning: signed, but not notarized. macOS still blocks the first start.' >&2
    fi
fi
mv -f "$work/HallJoy-macOS.dmg" build/HallJoy-macOS.dmg
echo "Ready: $PWD/build/HallJoy-macOS.dmg"
