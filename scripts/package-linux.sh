#!/usr/bin/env bash
# Packages the native desktop app for Linux the way the Tauri app was packaged, so the installs it made update in
# place: a .deb (package "dissent"), an .rpm (package "dissent") and an AppImage, each with /usr/bin/dissent-desktop,
# arti beside it, the Dissent.desktop entry (dissent:// links) and the icons. See docs/design/20-native-ui-iced.md,
# "Packaging and updates".
#
#   scripts/package-linux.sh <version> [<exe>] [<arti>] [<out dir>]
#
#   <exe>   the release build of apps/desktop-iced (default target/release/dissent-iced)
#   <arti>  scripts/build-arti.sh's output (default target/arti/arti-<arch>-unknown-linux-gnu)
#   <out>   where the packages go (default target/dist)
#
# Needs dpkg-deb, rpmbuild (package rpm) and, for the AppImage, what linuxdeploy's gtk plugin needs (pkg-config,
# libgtk-3-dev, file). The AppImage tools are the ones Tauri's bundler 2.10 used, downloaded into
# target/packaging-tools and checked against pinned hashes. Each package names its kind in
# /usr/lib/dissent-desktop/bundle-kind, which the app's updater reads to pick its file in latest.json.
set -euo pipefail

version="${1:?usage: scripts/package-linux.sh <version> [<exe>] [<arti>] [<out dir>]}"
version="${version#v}"
arch=$(uname -m)
case "$arch" in
  x86_64) deb_arch=amd64; image_arch=amd64 ;;
  aarch64) deb_arch=arm64; image_arch=aarch64 ;;
  *) echo "unsupported architecture $arch" >&2; exit 1 ;;
esac
exe="${2:-target/release/dissent-iced}"
arti="${3:-target/arti/arti-$arch-unknown-linux-gnu}"
out="${4:-target/dist}"
root="$PWD"
pack="$root/apps/desktop-iced/packaging"
work="$root/target/packaging-work/linux"
tools="$root/target/packaging-tools/linux-$arch"
for f in "$exe" "$arti"; do
  [[ -f "$f" ]] || { echo "missing $f" >&2; exit 1; }
done
rm -rf "$work"
mkdir -p "$work" "$tools" "$out"
out=$(cd "$out" && pwd)

# The files every package installs, under data/usr.
data="$work/data"
install -Dm755 "$exe" "$data/usr/bin/dissent-desktop"
install -Dm755 "$arti" "$data/usr/bin/arti"
install -Dm644 "$pack/linux/Dissent.desktop" "$data/usr/share/applications/Dissent.desktop"
for icon in 32x32:32x32.png 64x64:64x64.png 128x128:128x128.png 256x256:128x128@2x.png; do
  install -Dm644 "$pack/icons/${icon#*:}" "$data/usr/share/icons/hicolor/${icon%%:*}/apps/dissent-desktop.png"
done
installed_kb=$(du -sk "$data" | cut -f1)

# --- .deb ---------------------------------------------------------------------------------------------------------
deb="$work/deb"
cp -a "$data" "$deb"
install -Dm644 /dev/null "$deb/usr/lib/dissent-desktop/bundle-kind"
echo deb > "$deb/usr/lib/dissent-desktop/bundle-kind"
mkdir -p "$deb/DEBIAN"
# The libraries the app links that a desktop may lack (GTK for the tray menu, ALSA for sound) and the tray's indicator
# library, which it loads at run time.
cat > "$deb/DEBIAN/control" <<EOF
Package: dissent
Version: $version
Architecture: $deb_arch
Installed-Size: $installed_kb
Maintainer: dissent
Priority: optional
Section: net
Homepage: https://github.com/Kaakati/dissent
Depends: libgtk-3-0, libasound2 | libasound2t64, libayatana-appindicator3-1 | libappindicator3-1
Description: Decentralized chat
 Communities, direct messages and calls without a server.
EOF
(cd "$deb" && find usr -type f -exec md5sum {} + > DEBIAN/md5sums)
deb_file="$out/Dissent_${version}_${deb_arch}.deb"
dpkg-deb --root-owner-group -Zxz --build "$deb" "$deb_file"

# --- .rpm ---------------------------------------------------------------------------------------------------------
rpm_top="$work/rpm"
mkdir -p "$rpm_top"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
cp -a "$data" "$rpm_top/SOURCES/data"
# rpm wants a version without "-": a pre-release 0.2.0-rc.1 becomes 0.2.0~rc.1, which sorts before 0.2.0.
rpm_version="${version//-/\~}"
cat > "$rpm_top/SPECS/dissent.spec" <<EOF
%global debug_package %{nil}
%global _build_id_links none
%global __strip /bin/true
Name: dissent
Version: $rpm_version
Release: 1
Summary: Decentralized chat
License: MIT OR Apache-2.0
URL: https://github.com/Kaakati/dissent
# The tray's indicator library, which the app loads at run time; rpm finds the linked ones itself.
Recommends: libayatana-appindicator3

%description
Communities, direct messages and calls without a server.

%install
cp -a %{_sourcedir}/data/. %{buildroot}/
install -Dm644 /dev/null %{buildroot}/usr/lib/dissent-desktop/bundle-kind
echo rpm > %{buildroot}/usr/lib/dissent-desktop/bundle-kind

%files
/usr/bin/dissent-desktop
/usr/bin/arti
/usr/share/applications/Dissent.desktop
/usr/share/icons/hicolor/*/apps/dissent-desktop.png
%dir /usr/lib/dissent-desktop
/usr/lib/dissent-desktop/bundle-kind
EOF
rpmbuild --quiet --define "_topdir $rpm_top" -bb "$rpm_top/SPECS/dissent.spec"
cp "$rpm_top/RPMS/$arch/dissent-$rpm_version-1.$arch.rpm" "$out/Dissent-${version}-1.$arch.rpm"

# --- AppImage -----------------------------------------------------------------------------------------------------
# The tools Tauri's bundler 2.10 used: linuxdeploy 07333c6 and the old AppRun from tauri-apps/binary-releases, and
# its copy of the gtk plugin (packaging/linux/linuxdeploy-plugin-gtk.sh), which bundles GTK for the tray menu.
fetch() { # url file sha256
  if [[ ! -f "$2" ]] || [[ "$(sha256sum < "$2" | cut -d' ' -f1)" != "$3" ]]; then
    curl -sSfL --retry 3 -o "$2.part" "$1"
    got=$(sha256sum < "$2.part" | cut -d' ' -f1)
    [[ "$got" == "$3" ]] || { echo "$1 has sha256 $got, expected $3" >&2; rm -f "$2.part"; exit 1; }
    mv "$2.part" "$2"
    chmod +x "$2"
  fi
}
releases=https://github.com/tauri-apps/binary-releases/releases/download
case "$arch" in
  x86_64)
    fetch "$releases/apprun-old/AppRun-x86_64" "$tools/AppRun" f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f
    fetch "$releases/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage" "$tools/linuxdeploy.AppImage" 36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62 ;;
  aarch64)
    fetch "$releases/apprun-old/AppRun-aarch64" "$tools/AppRun" 072f17c0895a85c490282fe5395c5007e5fc75da727e553b3b8fb680feb11578
    fetch "$releases/linuxdeploy-07333c6/linuxdeploy-aarch64.AppImage" "$tools/linuxdeploy.AppImage" 556ab80baa98e600aa80f0dcedfb70bca0e1ce7e9f147fb345be3fcc3e91b2b1 ;;
esac
# A copy without the AppImage magic bytes, as Tauri does, so an AppImage launcher in binfmt does not take it over.
cp "$tools/linuxdeploy.AppImage" "$work/linuxdeploy"
dd if=/dev/zero bs=1 count=3 seek=8 conv=notrunc of="$work/linuxdeploy" 2>/dev/null
install -m755 "$pack/linux/linuxdeploy-plugin-gtk.sh" "$work/linuxdeploy-plugin-gtk.sh"

appdir="$work/Dissent.AppDir"
cp -a "$data" "$appdir"
install -m755 "$tools/AppRun" "$appdir/AppRun"
cp "$pack/icons/128x128@2x.png" "$appdir/Dissent.png"
ln -s Dissent.png "$appdir/.DirIcon"
ln -s usr/share/applications/Dissent.desktop "$appdir/Dissent.desktop"
image="$out/Dissent_${version}_${image_arch}.AppImage"
rm -f "$image"
(cd "$work" && PATH="$work:$PATH" OUTPUT="$image" ARCH="$arch" APPIMAGE_EXTRACT_AND_RUN=1 \
  ./linuxdeploy --appimage-extract-and-run --verbosity 2 --appdir "$appdir" --plugin gtk --output appimage)
[[ -f "$image" ]] || { echo "linuxdeploy made no AppImage" >&2; exit 1; }

ls -la "$deb_file" "$out/Dissent-${version}-1.$arch.rpm" "$image"
