#!/bin/sh
# Builds the Windows package from nothing, on a Mac: target/windows-package/SoftPresenter-Windows.zip.
#
#   scripts/windows-package.sh
#
# It cross-builds the program for 64-bit Windows (the mingw-w64 toolchain, Homebrew's
# x86_64-w64-mingw32-gcc, and the Rust target x86_64-pc-windows-gnu), takes the project's own
# LGPL FFmpeg for Windows as its release publishes it (scripts/ffmpeg-windows-published.sh), and
# gathers them with the WebView2 loader, the sample backgrounds, the licences and a READ ME
# into a folder that unzips anywhere and runs from where it is. The program is built with
# this computer's home folder shortened to "~", and the script stops if any file of the
# package still has it.
#
# The FFmpeg must be exactly that build: the app copies the FFmpeg beside it only when the two
# programs have the SHA-256s it was built with (crates/sp-app/src/ffmpeg_fetch.rs), and otherwise
# downloads it at its first start. The script stops if the package's programs have any other.
#
#   SP_FFMPEG_LOCAL=1 scripts/windows-package.sh
#
# builds FFmpeg here instead (scripts/build-ffmpeg.sh windows), for when the published zip can't
# be reached. That build has other SHA-256s, so the app doesn't use it, and the script says so.
set -eu
cd "$(dirname "$0")/.."

# The version the READ ME names: a release's (SOFTPRESENTER_RELEASE_VERSION, which the build
# reads too), or the one in Cargo.toml.
version=${SOFTPRESENTER_RELEASE_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
target=x86_64-pc-windows-gnu
root=target/windows-package
# The commit it is built from, which its reports say.
SOFTPRESENTER_GIT_COMMIT=$(scripts/source-commit.sh)
export SOFTPRESENTER_GIT_COMMIT
folder=$root/SoftPresenter-Windows

# FFmpeg first, so a zip that can't be had stops the build in seconds, not after the program.
if [ "${SP_FFMPEG_LOCAL:-}" = 1 ]; then
    scripts/build-ffmpeg.sh windows
    ffmpeg=target/ffmpeg-windows
else
    if ! scripts/ffmpeg-windows-published.sh; then
        echo "error: the project's FFmpeg for Windows couldn't be had (above). SP_FFMPEG_LOCAL=1 builds one here instead, which the app won't use: it downloads its own at its first start." >&2
        exit 1
    fi
    ffmpeg=target/ffmpeg-windows-published
fi

# Take only Microsoft's x64 loader and its licence from the pinned WebView2 SDK. The
# browser runtime is serviced by Windows and is not part of this package.
webview2_sdk=1.0.3800.47
webview2_sha=86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5
mkdir -p "$root"
webview2_tmp=$(mktemp -d "$root/.webview2.XXXXXX")
trap 'rm -rf "$webview2_tmp"' EXIT
sdk="$webview2_tmp/sdk.nupkg"
curl --fail --silent --show-error --location --retry 3 \
    "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$webview2_sdk/microsoft.web.webview2.$webview2_sdk.nupkg" \
    --output "$sdk"
loader_entry=$(unzip -Z1 "$sdk" | awk '
    tolower($0) == "build/native/x64/webview2loader.dll" ||
    tolower($0) == "runtimes/win-x64/native/webview2loader.dll" { print; exit }
')
if [ -z "$loader_entry" ]; then
    echo "error: the WebView2 SDK did not contain an x64 loader" >&2
    exit 1
fi
unzip -p "$sdk" "$loader_entry" >"$webview2_tmp/WebView2Loader.dll"
if [ "$(shasum -a 256 "$webview2_tmp/WebView2Loader.dll" | cut -d' ' -f1)" != "$webview2_sha" ]; then
    echo "error: WebView2Loader.dll did not match the expected SHA-256" >&2
    exit 1
fi
unzip -Cp "$sdk" LICENSE.txt >"$webview2_tmp/WebView2-LICENSE.txt"

# The program is built in a folder of its own outside the home folder. The import libraries the
# linker makes for Windows' DLLs are named after the folder they are made in, and those names stay
# in the program ("_head__Users_<name>_…"), where --remap-path-prefix doesn't reach them. The
# folder must be this user's own (made private here), or the build stops. Each checkout has its
# own (named by a hash of where it is, which says nothing of the path), as two must never share one.
build=${SOFTPRESENTER_WINDOWS_BUILD:-/private/tmp/softpresenter-windows-build-$(id -u)-$(pwd | shasum | cut -c1-8)}
mkdir -p "$build"
chmod 700 "$build"
if [ "$(stat -f %u "$build")" != "$(id -u)" ]; then
    echo "error: $build belongs to another user; set SOFTPRESENTER_WINDOWS_BUILD to a folder of your own" >&2
    exit 1
fi
RUSTFLAGS="--remap-path-prefix=$HOME=~" CARGO_TARGET_DIR="$build" cargo build --release --target "$target" -p sp-app

rm -rf "$folder" "$root/SoftPresenter-Windows.zip"
mkdir -p "$folder/Backgrounds" "$folder/Licences"
# The program's own name for itself isn't relied on; it is called what people will see.
cp "$build/$target/release/softpresenter.exe" "$folder/SoftPresenter.exe"
cp "$ffmpeg/bin/ffmpeg.exe" "$ffmpeg/bin/ffprobe.exe" "$webview2_tmp/WebView2Loader.dll" "$folder/"
cp assets/backgrounds/*.jpg assets/backgrounds/*.mp4 "$folder/Backgrounds/"

# The licences: the app's own, the notices, and those of what ships beside it.
cp LICENSE "$folder/Licences/SoftPresenter-GPL-3.0.txt"
cp NOTICE.md ADDITIONAL-PERMISSION.md "$folder/Licences/"
cp "$ffmpeg/COPYING.LGPLv2.1" "$folder/Licences/COPYING.LGPLv2.1"
cp "$ffmpeg/LICENSE.md" "$folder/Licences/FFmpeg-LICENSE.md"
cp "$ffmpeg/SOURCE.txt" "$folder/Licences/FFmpeg-SOURCE.txt"
cp crates/sp-render/fonts/OFL.txt "$folder/Licences/SoftPresenterSans-OFL.txt"
cp crates/sp-render/fonts/AUTHORS.txt "$folder/Licences/SoftPresenterSans-AUTHORS.txt"
cp crates/sp-render/fonts/Carlito-OFL.txt "$folder/Licences/Carlito-OFL.txt"
cp crates/sp-app/fonts/Inter-LICENSE.txt "$folder/Licences/Inter-OFL.txt"
cp crates/sp-app/fonts/JetBrainsMono-OFL.txt "$folder/Licences/JetBrainsMono-OFL.txt"
cp crates/sp-app/fonts/JetBrainsMono-AUTHORS.txt "$folder/Licences/JetBrainsMono-AUTHORS.txt"
cp assets/backgrounds/README.md "$folder/Licences/Backgrounds-CC0.md"
cp docs/licences/webview2.md "$webview2_tmp/WebView2-LICENSE.txt" "$folder/Licences/"

cat >"$folder/READ ME.txt" <<TEXT
SoftPresenter $version for Windows
==================================

What you need: Windows 10 or 11, 64-bit.

To start
--------
1. Unzip the whole SoftPresenter-Windows folder anywhere you like (the Desktop is fine).
   Keep the files in it together: SoftPresenter.exe, ffmpeg.exe and ffprobe.exe (they play
   videos), WebView2Loader.dll (web pages and captions), and the Backgrounds folder.
2. Open the folder and double-click SoftPresenter.exe.

"Windows protected your PC"
---------------------------
SoftPresenter's own builds are signed, so Windows names their publisher when it asks
whether to run the program. A new program can still get a blue box saying "Windows
protected your PC" the first time: click "More info", then "Run anyway". Windows asks
only once for each copy. A copy built from source isn't signed, and gets that box.

NDI (sending slides to other computers on the network)
------------------------------------------------------
SoftPresenter uses the NDI runtime that comes with NDI Tools (version 6 or 5), which is
free from https://ndi.video. Install NDI Tools first if you want to send a screen over NDI.
Without it, everything else works and the NDI choices say it isn't installed.

The Windows firewall
--------------------
The first time you switch on NDI output or Remote Control, Windows Firewall asks whether to
allow SoftPresenter. Choose "Allow" for private networks. NDI, and phones on the church
network, can't reach SoftPresenter without it.

Where your things are kept
--------------------------
Songs, Bibles, settings and everything you make are kept in your own folder:
  %APPDATA%\\SoftPresenter
To open it, press the Windows key and R together, type  %APPDATA%\\SoftPresenter  and press
Enter. To move to another computer, or to keep a copy, copy that folder. Deleting the
SoftPresenter-Windows folder doesn't delete it.

If something goes wrong
-----------------------
SoftPresenter writes a log of what happens, in the same folder:
  %APPDATA%\\SoftPresenter\\SoftPresenter.log
Send that file with a few words about what you were doing and the time it happened. It
stays on your computer; nothing is sent anywhere unless you send it.

Licences
--------
SoftPresenter is free software under the GNU General Public License. The Licences folder has
that licence and the notices for the parts that come with it: FFmpeg (LGPL, with a note of
its exact source), the SoftPresenter Sans, Inter and JetBrains Mono typefaces (Open Font
Licence), the WebView2 loader (Microsoft), and the sample backgrounds (CC0).
TEXT
# Windows' Notepad shows line ends properly with either, but older tools want CR LF.
sed 's/$/\r/' "$folder/READ ME.txt" >"$folder/READ ME.crlf"
mv "$folder/READ ME.crlf" "$folder/READ ME.txt"

# A package that has this computer's home folder written into it must not leave: as a path, or
# with its slashes made underscores, as names made from a path are.
home_named=$(printf %s "$HOME" | tr / _)
for file in SoftPresenter.exe ffmpeg.exe ffprobe.exe WebView2Loader.dll; do
    count=$(strings "$folder/$file" | grep -c -e "$HOME" -e "$home_named" || true)
    echo "home folder in $file: $count"
    if [ "$count" != 0 ]; then
        echo "error: $file has a folder of this computer written into it" >&2
        exit 1
    fi
done

# Windows' "N" editions have no Media Foundation until its Media Feature Pack is added, and a
# program that names a missing library in its imports never starts there. The app looks its
# functions up when a camera is asked for (crates/sp-capture/src/windows/media_foundation.rs); one
# call to the `windows` crate's own would link the library again, so the package stops here.
imports=$(x86_64-w64-mingw32-objdump -p "$folder/SoftPresenter.exe" | sed -n 's/^[[:space:]]*DLL Name: //p')
if [ -z "$imports" ]; then
    echo "error: the libraries SoftPresenter.exe needs couldn't be read (x86_64-w64-mingw32-objdump)" >&2
    exit 1
fi
if printf '%s\n' "$imports" | grep -i '^mf'; then
    echo "error: SoftPresenter.exe needs the libraries above to start, which Windows' N editions don't have" >&2
    exit 1
fi
echo "Media Foundation in SoftPresenter.exe's imports: none"

# The FFmpeg beside the program must be the app's own, or the app never uses it (above).
src=crates/sp-app/src/ffmpeg_fetch.rs
ffmpeg_sha=$(sed -n 's/^pub const FFMPEG_SHA256: &str = "\([0-9a-f]*\)";.*/\1/p' "$src")
ffprobe_sha=$(sed -n 's/^pub const FFPROBE_SHA256: &str = "\([0-9a-f]*\)";.*/\1/p' "$src")
for pair in "ffmpeg.exe=$ffmpeg_sha" "ffprobe.exe=$ffprobe_sha"; do
    file=${pair%%=*}
    have=$(shasum -a 256 "$folder/$file" | cut -d' ' -f1)
    if [ -n "${pair#*=}" ] && [ "$have" = "${pair#*=}" ]; then
        echo "$file: the app's own FFmpeg (SHA-256 $have)"
    elif [ "${SP_FFMPEG_LOCAL:-}" = 1 ] && [ -z "${SOFTPRESENTER_RELEASE_VERSION:-}" ]; then
        echo "warning: $file was built here (SP_FFMPEG_LOCAL=1), with SHA-256 $have, not the app's own (${pair#*=}). SoftPresenter won't use it: at its first start on each computer it downloads its own (23 MB, over the internet)." >&2
    else
        # (A release's updater refuses an FFmpeg that is neither the app's own nor signed.)
        echo "error: $file in the package has SHA-256 $have; the app expects ${pair#*=} ($src)" >&2
        exit 1
    fi
done

# Every file against the rules the app's updater applies to a new version before it puts it in
# (crates/sp-app/src/updates/install/rules.rs, compiled into the check from there), and the
# program must say the version it was built as (its version resource, crates/sp-app/build.rs),
# which the updater reads: a package installed copies would refuse stops here.
want=${SOFTPRESENTER_DEV_VERSION:-$version}
rustc --edition 2024 -O --crate-name windows_package_check scripts/windows-package-check.rs -o "$root/windows-package-check"
"$root/windows-package-check" "$folder" "$want"

(cd "$root" && zip -qr -X SoftPresenter-Windows.zip SoftPresenter-Windows)
echo "built $root/SoftPresenter-Windows.zip: $(du -h "$root/SoftPresenter-Windows.zip" | cut -f1)"
