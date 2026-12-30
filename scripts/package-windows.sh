#!/usr/bin/env bash
# Builds the Windows installers of the native app: the NSIS setup.exe and the MSI, from
# apps/desktop-iced/packaging/windows. Both install over a Tauri install of Dissent in place (same folder, exe name,
# registry keys and shortcuts; see the header of installer.nsi and main.wxs).
#
#   scripts/package-windows.sh <version> [<exe>] [<arti.exe>] [<out dir>]
#
#   <exe>       default target/release/dissent-iced.exe (cargo build --release -p dissent-desktop-iced)
#   <arti.exe>  default target/arti/arti-x86_64-pc-windows-msvc.exe (scripts/build-arti.sh)
#   <out dir>   default target/dist
#
# Writes <out>/Dissent_<version>_x64-setup.exe and <out>/Dissent_<version>_x64_en-US.msi. The tools (NSIS 3.13 with
# Tauri's nsis_tauri_utils plugin, WiX 3.14) are downloaded once into target/packaging-tools, each checked against
# the hash tauri-bundler 2.10.4 pins for it. Runs in Git Bash on Windows.
set -euo pipefail
cd "$(dirname "$0")/.."

version="${1:?usage: scripts/package-windows.sh <version> [<exe>] [<arti.exe>] [<out dir>]}"
exe="${2:-target/release/dissent-iced.exe}"
arti="${3:-target/arti/arti-x86_64-pc-windows-msvc.exe}"
out="${4:-target/dist}"
src="apps/desktop-iced/packaging"
tools="target/packaging-tools"
work="target/packaging-work/windows"

for f in "$exe" "$arti"; do
  [[ -f "$f" ]] || { echo "missing $f" >&2; exit 1; }
done
# Windows wants X.Y.Z[.B] numbers in both installers: a pre-release keeps only X.Y.Z.
numeric="${version%%[-+]*}"
[[ "$numeric" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version $version is not X.Y.Z[-pre]" >&2; exit 1; }

win() { cygpath -w "$(realpath "$1")"; }

# fetch <url> <file> <sha1|sha256> <hash>
fetch() {
  local url="$1" file="$2" algo="$3" want="$4" got
  if [[ ! -f "$file" ]]; then
    curl -sSfL --retry 3 -o "$file.part" "$url"
    mv "$file.part" "$file"
  fi
  got=$("${algo}sum" < "$file" | cut -d' ' -f1)
  if [[ "${got,,}" != "${want,,}" ]]; then
    rm -f "$file"
    echo "$url has $algo $got, expected $want" >&2
    exit 1
  fi
}

# Unpacks a zip into a folder. GitHub's Windows runners have no `unzip` in Git Bash; PowerShell always has
# Expand-Archive.
extract() {
  local zip="$1" dir="$2"
  mkdir -p "$dir"
  if command -v unzip >/dev/null 2>&1; then
    unzip -q "$zip" -d "$dir"
  else
    powershell.exe -NoProfile -NonInteractive -Command "Expand-Archive -LiteralPath '$(win "$zip")' -DestinationPath '$(win "$dir")' -Force"
  fi
}

mkdir -p "$tools" "$out"
rm -rf "$work"
mkdir -p "$work"

# ---- tools: the URLs and hashes tauri-bundler 2.10.4 uses ----
if [[ ! -x "$tools/nsis-3.13/makensis.exe" ]]; then
  fetch https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip \
    "$tools/nsis-3.13.zip" sha1 DB14F8AF2EA346B786C6AE19343F61AAF5E09B8E
  rm -rf "$tools/nsis-3.13"
  extract "$tools/nsis-3.13.zip" "$tools"
fi
plugins="$tools/nsis-plugins"
mkdir -p "$plugins"
fetch https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.5.3/nsis_tauri_utils.dll \
  "$plugins/nsis_tauri_utils.dll" sha1 75197FEE3C6A814FE035788D1C34EAD39349B860
if [[ ! -f "$tools/wix314/candle.exe" ]]; then
  fetch https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip \
    "$tools/wix314-binaries.zip" sha256 6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31
  rm -rf "$tools/wix314"
  extract "$tools/wix314-binaries.zip" "$tools/wix314"
fi

# ---- inputs, under the names they are installed as ----
cp "$exe" "$work/dissent-desktop.exe"
cp "$arti" "$work/arti.exe"
printf 'msi' > "$work/bundle-kind"
cp "$src/windows/"* "$work/"
cp "$src/icons/icon.ico" "$work/icon.ico"
size_kb=$(( ($(stat -c %s "$work/dissent-desktop.exe") + $(stat -c %s "$work/arti.exe")) / 1024 ))

# ---- NSIS ----
setup="Dissent_${version}_x64-setup.exe"
(
  cd "$work"
  "../../../$tools/nsis-3.13/makensis.exe" -V3 -INPUTCHARSET UTF8 \
    "-DVERSION=$version" \
    "-DVERSIONWITHBUILD=$numeric.0" \
    "-DMAINBINARYSRCPATH=$(win dissent-desktop.exe)" \
    "-DARTISRCPATH=$(win arti.exe)" \
    "-DOUTFILE=$(win .)\\$setup" \
    "-DADDITIONALPLUGINSPATH=$(win "../../../$plugins")" \
    "-DINSTALLERICON=$(win icon.ico)" \
    "-DESTIMATEDSIZE=$size_kb" \
    installer.nsi
)
mv "$work/$setup" "$out/$setup"

# ---- MSI ----
msi="Dissent_${version}_x64_en-US.msi"
wix="$tools/wix314"
(
  cd "$work"
  "../../../$wix/candle.exe" -nologo -arch x64 \
    -ext "$(win "../../../$wix/WixUIExtension.dll")" -ext "$(win "../../../$wix/WixUtilExtension.dll")" \
    "-dVersion=$numeric" \
    "-dMainBinary=$(win dissent-desktop.exe)" \
    "-dArti=$(win arti.exe)" \
    "-dBundleKind=$(win bundle-kind)" \
    "-dIcon=$(win icon.ico)" \
    -out main.wixobj main.wxs
  "../../../$wix/light.exe" -nologo \
    -ext "$(win "../../../$wix/WixUIExtension.dll")" -ext "$(win "../../../$wix/WixUtilExtension.dll")" \
    -cultures:en-us -loc en-US.wxl -out "$msi" main.wixobj
)
mv "$work/$msi" "$out/$msi"

echo "built $out/$setup"
echo "built $out/$msi"
