#!/bin/sh
# Builds SoftPresenter's Windows installer (packaging/windows/SoftPresenter.nsi) from the Windows
# package, with NSIS 3.08 or newer (`brew install makensis`, or `makensis` from a Linux
# distribution). The installer is for one user, needs no administrator, and installs in
# %LOCALAPPDATA%\Programs\SoftPresenter (see the top of the .nsi).
#
#   scripts/windows-installer.sh ZIP [--uninstaller SIGNED.exe] [--version V] [--out SETUP.exe]
#   scripts/windows-installer.sh --uninstaller-only OUT.exe
#
# ZIP is the Windows package (scripts/windows-package.sh or a development build's zip), already
# signed if the installer is to be shared (scripts/windows-sign.sh ZIP): the programs go in as
# they are. The installer is written beside it as NAME-setup.exe (a "-signed" at the end of the
# name is dropped), or --out. The version people see is --version, else the VERSION file beside
# the zip, else SOFTPRESENTER_RELEASE_VERSION, else Cargo.toml's.
#
# Signing: the installer is signed afterwards like any program (scripts/windows-sign.sh
# SETUP.exe). Its uninstaller is made inside it, so to sign that too, make it first:
#   1. scripts/windows-installer.sh --uninstaller-only uninstall.exe
#   2. scripts/windows-sign.sh uninstall.exe                      -> uninstall-signed.exe
#   3. scripts/windows-installer.sh ZIP --uninstaller uninstall-signed.exe
#   4. scripts/windows-sign.sh NAME-setup.exe                     -> NAME-setup-signed.exe
# Steps 1 and 3 run where NSIS is, 2 and 4 where the signing account is. Without --uninstaller
# the installer writes an unsigned uninstaller of its own.
#
# The installer carries Microsoft's Evergreen bootstrapper for the WebView2 runtime, run only
# where the runtime is missing. It is downloaded from the address below (where Microsoft's link
# https://go.microsoft.com/fwlink/p/?LinkId=2124703 led on 16 December 2026), checked against its
# size and SHA-256, and kept in target/webview2-bootstrapper. When Microsoft replaces it, take the
# new file from that link, check that Microsoft Corporation signed it, and change the three
# values together.
set -eu
cd "$(dirname "$0")/.."
root=$(pwd)

bootstrapper_url=https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/6bc1cc9e-830a-4e02-b84e-12837808139d/MicrosoftEdgeWebview2Setup.exe
bootstrapper_size=1993952
bootstrapper_sha=aa0d34bc63ae42c4f6164c2ee6ecfdf573004a2d073234ef23394a8d8ada2577

zip='' uninstaller='' uninstaller_only='' version='' out=''
while [ $# -gt 0 ]; do
    case "$1" in
    --uninstaller) uninstaller=$2; shift 2 ;;
    --uninstaller-only) uninstaller_only=$2; shift 2 ;;
    --version) version=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) zip=$1; shift ;;
    esac
done
usage() {
    echo "usage: scripts/windows-installer.sh ZIP [--uninstaller SIGNED.exe] [--version V] [--out SETUP.exe]" >&2
    echo "       scripts/windows-installer.sh --uninstaller-only OUT.exe" >&2
    exit 2
}
fail() { echo "error: $*" >&2; exit 1; }
absolute() { case "$1" in /*) printf '%s' "$1" ;; *) printf '%s/%s' "$root" "$1" ;; esac; }
sha256() { if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1; }

# makensis stops with std::bad_alloc where the locale isn't UTF-8 (an ssh session's plain C).
case "$(locale charmap 2>/dev/null)" in UTF-8) ;; *) export LC_ALL=C.UTF-8 ;; esac
makensis=${SOFTPRESENTER_MAKENSIS:-makensis}
command -v "$makensis" >/dev/null 2>&1 || fail "NSIS's makensis is needed (brew install makensis), or set SOFTPRESENTER_MAKENSIS"
nsis_version=$("$makensis" -VERSION | sed 's/^v//')
case "$nsis_version" in
3.0[8-9]* | 3.[1-9]* | [4-9].*) ;;
*) fail "NSIS $nsis_version is too old: 3.08 or newer is needed" ;;
esac

script=$root/packaging/windows/SoftPresenter.nsi
icon=$root/assets/icons/SoftPresenter.ico
work=$(mktemp -d "${TMPDIR:-/tmp}/sp-windows-installer.XXXXXX")
trap 'rm -rf "$work"' EXIT

if [ -n "$uninstaller_only" ]; then
    [ -z "$zip" ] || usage
    target=$(absolute "$uninstaller_only")
    rm -f "$target"
    "$makensis" -INPUTCHARSET UTF8 -V2 -DICON="$icon" -DUNINSTALLER_ONLY="$target" "$script"
    rm -f "$target.installer-unused.exe"
    [ -s "$target" ] || fail "NSIS made no uninstaller"
    echo "built the uninstaller: $target (SHA-256 $(sha256 "$target"))"
    exit 0
fi
case "$zip" in *.zip) [ -f "$zip" ] ;; *) false ;; esac || usage
zip=$(absolute "$zip")
if [ -n "$uninstaller" ]; then
    uninstaller=$(absolute "$uninstaller")
    [ -s "$uninstaller" ] || fail "no uninstaller at $uninstaller"
fi

# The version, and the same as four numbers for the file's details.
if [ -z "$version" ] && [ -f "$(dirname "$zip")/VERSION" ]; then
    version=$(tr -d ' \r\n' <"$(dirname "$zip")/VERSION")
fi
[ -n "$version" ] || version=${SOFTPRESENTER_RELEASE_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]*)?$' || fail "a version is like 0.9.0 or 0.9.0-dev.37, not $version"
numbers=$(printf '%s' "$version" | sed -E 's/^([0-9]+\.[0-9]+\.[0-9]+).*/\1/')
build=$(printf '%s' "$version" | sed -nE 's/^[0-9]+\.[0-9]+\.[0-9]+-.*[^0-9]([0-9]+)$/\1/p')
viversion="$numbers.${build:-0}"

# The package, unpacked: the folder that holds SoftPresenter.exe.
mkdir "$work/package"
unzip -q "$zip" -d "$work/package"
program=$(find "$work/package" -maxdepth 2 -name SoftPresenter.exe -type f | head -1)
[ -n "$program" ] || fail "$zip holds no SoftPresenter.exe at its top or one folder down"
source=$(dirname "$program")

# Microsoft's bootstrapper, checked before it is used.
cache=$root/target/webview2-bootstrapper
bootstrapper=$cache/MicrosoftEdgeWebview2Setup.exe
mkdir -p "$cache"
bootstrapper_ok() {
    [ -f "$bootstrapper" ] && [ "$(wc -c <"$bootstrapper" | tr -d ' ')" = "$bootstrapper_size" ] &&
        [ "$(sha256 "$bootstrapper")" = "$bootstrapper_sha" ]
}
if ! bootstrapper_ok; then
    rm -f "$bootstrapper"
    curl -fsSL --retry 3 -o "$bootstrapper.part" "$bootstrapper_url" || fail "couldn't download $bootstrapper_url"
    mv "$bootstrapper.part" "$bootstrapper"
    bootstrapper_ok || { rm -f "$bootstrapper"; fail "$bootstrapper_url isn't the file expected ($bootstrapper_size bytes, SHA-256 $bootstrapper_sha)"; }
fi

if [ -z "$out" ]; then
    name=$(basename "$zip" .zip)
    out="$(dirname "$zip")/${name%-signed}-setup.exe"
fi
out=$(absolute "$out")
rm -f "$out"
echo "building the installer for SoftPresenter $version ($viversion) from $zip"
set -- -INPUTCHARSET UTF8 -V2 -DVERSION="$version" -DVIVERSION="$viversion" -DSOURCE="$source" \
    -DOUT="$out" -DICON="$icon" -DWEBVIEW2="$bootstrapper"
[ -z "$uninstaller" ] || set -- "$@" -DUNINSTALLER="$uninstaller"
"$makensis" "$@" "$script"
[ -s "$out" ] || fail "NSIS made no installer"
echo "built $out: $(du -h "$out" | cut -f1), SHA-256 $(sha256 "$out")"
[ -n "$uninstaller" ] || echo "note: its uninstaller isn't signed (see the top of this script)"
