#!/usr/bin/env bash
# Packages the native desktop app for macOS the way the Tauri app was packaged, so its installs update in place:
# Dissent.app (bundle id chat.dissent.desktop, executable dissent-desktop, arti beside it in Contents/MacOS, dissent://
# links), the DMG people install from, and Dissent_<arch>.app.tar.gz, the file the in-app updaters (Tauri's and the
# native app's) swap the installed bundle with. See docs/design/20-native-ui-iced.md, "Packaging and updates".
#
#   scripts/package-macos.sh <version> <rust target> [<exe>] [<arti>] [<out dir>]
#
#   <rust target>  aarch64-apple-darwin or x86_64-apple-darwin
#   <exe>          the release build of apps/desktop-iced (default target/<target>/release/dissent-iced)
#   <arti>         scripts/build-arti.sh's output (default target/arti/arti-<target>)
#   <out>          where the files go (default target/dist)
#
# Signing: with APPLE_SIGNING_IDENTITY (a "Developer ID Application: ..." identity in the keychain) the bundle is
# signed with the hardened runtime, and with APPLE_ID, APPLE_PASSWORD (an app-specific password) and APPLE_TEAM_ID as
# well it is notarized and stapled. Without them it is signed ad hoc, as the Tauri builds were: Gatekeeper then asks
# people to allow the app once. The names are the ones Tauri's bundler reads.
set -euo pipefail

version="${1:?usage: scripts/package-macos.sh <version> <rust target> [<exe>] [<arti>] [<out dir>]}"
version="${version#v}"
target="${2:?usage: scripts/package-macos.sh <version> <rust target> [<exe>] [<arti>] [<out dir>]}"
case "$target" in
  aarch64-apple-darwin) arch=aarch64 ;;
  x86_64-apple-darwin) arch=x64 ;;
  *) echo "unsupported target $target" >&2; exit 1 ;;
esac
exe="${3:-target/$target/release/dissent-iced}"
arti="${4:-target/arti/arti-$target}"
out="${5:-target/dist}"
root="$PWD"
pack="$root/apps/desktop-iced/packaging"
work="$root/target/packaging-work/macos-$arch"
for f in "$exe" "$arti"; do
  [[ -f "$f" ]] || { echo "missing $f" >&2; exit 1; }
done
rm -rf "$work"
mkdir -p "$work" "$out"
out=$(cd "$out" && pwd)

# CFBundleVersion takes numbers only: a pre-release 0.2.0-rc.1 is 0.2.0 there, the full version stays in the
# short version string.
app="$work/Dissent.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed -e "s/@VERSION@/$version/" "$pack/macos/Info.plist" > "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion ${version%%-*}" "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"
install -m755 "$exe" "$app/Contents/MacOS/dissent-desktop"
install -m755 "$arti" "$app/Contents/MacOS/arti"
cp "$pack/icons/icon.icns" "$app/Contents/Resources/icon.icns"

if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  # arti first: a bundle's signature covers the code inside it, which must be signed already.
  for f in "$app/Contents/MacOS/arti" "$app"; do
    codesign --force --timestamp --options runtime --entitlements "$pack/macos/entitlements.plist" \
      --sign "$APPLE_SIGNING_IDENTITY" "$f"
  done
  if [[ -n "${APPLE_ID:-}" && -n "${APPLE_PASSWORD:-}" && -n "${APPLE_TEAM_ID:-}" ]]; then
    (cd "$work" && ditto -c -k --keepParent Dissent.app notarize.zip)
    xcrun notarytool submit "$work/notarize.zip" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" \
      --team-id "$APPLE_TEAM_ID" --wait
    xcrun stapler staple "$app"
    rm "$work/notarize.zip"
  else
    echo "::warning::APPLE_ID, APPLE_PASSWORD or APPLE_TEAM_ID is not set; the app is signed but not notarized"
  fi
else
  codesign --force --sign - "$app/Contents/MacOS/arti"
  codesign --force --sign - "$app"
fi
codesign --verify --strict --verbose=2 "$app"

# The updaters unpack the archive without its first folder, so it must hold Dissent.app and nothing beside it. No
# AppleDouble (._) files: COPYFILE_DISABLE.
(cd "$work" && COPYFILE_DISABLE=1 tar -czf "$out/Dissent_$arch.app.tar.gz" Dissent.app)

dmg_dir="$work/dmg"
mkdir -p "$dmg_dir"
cp -R "$app" "$dmg_dir/"
ln -s /Applications "$dmg_dir/Applications"
rm -f "$out/Dissent_${version}_$arch.dmg"
hdiutil create -quiet -volname Dissent -srcfolder "$dmg_dir" -fs HFS+ -format UDZO -ov "$out/Dissent_${version}_$arch.dmg"
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$out/Dissent_${version}_$arch.dmg"
fi

ls -la "$out/Dissent_$arch.app.tar.gz" "$out/Dissent_${version}_$arch.dmg"
