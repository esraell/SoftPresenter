#!/bin/sh
# Puts a signed, notarized SoftPresenter.app in a disk image for downloading, on the Mac that
# holds the Developer ID, after scripts/macos-sign-notarize.sh: the image holds the app and a
# shortcut to the Applications folder, to drag it onto. The image is signed with the Developer
# ID, notarized and stapled too, and checked as macOS checks a download.
#
#   scripts/macos-dmg.sh APP_OR_ZIP [--out DMG] [--no-notarize]
#
# APP_OR_ZIP is the notarized SoftPresenter.app, or the zip macos-sign-notarize.sh made (the app
# at its top or one folder down). The app goes in as it is, never signed again: it must already
# carry the Developer ID's signature and a stapled ticket. The image is written beside the input,
# as NAME.dmg (a zip's name without "-notarized"; SoftPresenter.dmg for an app), or --out.
# --no-notarize signs the image without notarizing it, for trying the script (the app inside must
# still be notarized; macOS warns about the image itself).
#
# The image is a compressed read-only image (UDZO) of an HFS+ volume named SoftPresenter, which
# every macOS since long before 11 opens, made by macOS's own hdiutil. Its window opens as designed:
# the background picture (packaging/macos/dmg/background.png and @2x, joined here into one file
# that is sharp on every screen) and its layout (packaging/macos/dmg/DS_Store: the window's size,
# the icons' places). The layout is a committed file, made by make-ds-store.py beside it, so this
# script never asks the Finder for anything.
#
# What it needs, never from this repository, is read by scripts/macos-developer-id.sh: the
# identity by its SHA-1, and the notary key. The system's tools are called by their full paths,
# and it refuses to run with the shell's tracing on (sh -x), which would print the notary key's
# settings.
set -eu
case $- in *x*) echo "error: shell tracing (set -x) would print the signing settings: run it without" >&2; exit 2 ;; esac
here=$(cd "$(dirname "$0")" && pwd)
. "$here/macos-developer-id.sh"
look=$(cd "$here/../packaging/macos/dmg" && pwd)

input= out= notarize=1
while [ $# -gt 0 ]; do
    case "$1" in
    --out) out=$2; shift 2 ;;
    --no-notarize) notarize=; shift ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) input=$1; shift ;;
    esac
done
if [ -z "$input" ] || [ ! -e "$input" ]; then
    echo "usage: scripts/macos-dmg.sh APP_OR_ZIP [--out DMG] [--no-notarize]" >&2
    exit 2
fi
fail() { echo "error: $*" >&2; exit 1; }

developer_id
[ -z "$notarize" ] || notary_key

work=$(mktemp -d "${TMPDIR:-/tmp}/sp-dmg.XXXXXX")
mounted=
cleanup() {
    if [ -n "$mounted" ]; then /usr/bin/hdiutil detach -quiet "$mounted" 2>/dev/null || true; fi
    rm -rf "$work"
}
trap cleanup EXIT

input=$(cd "$(dirname "$input")" && pwd)/$(basename "$input")
case "$input" in
*.app)
    app=$input
    [ -n "$out" ] || out="$(dirname "$app")/SoftPresenter.dmg"
    ;;
*.zip)
    mkdir "$work/unpacked"
    /usr/bin/ditto -x -k "$input" "$work/unpacked"
    app=$(find "$work/unpacked" -maxdepth 2 -name SoftPresenter.app -type d | head -1)
    [ -n "$app" ] || fail "$input holds no SoftPresenter.app at its top or one folder down"
    name=$(basename "$input" .zip)
    [ -n "$out" ] || out="$(dirname "$input")/${name%-notarized}.dmg"
    ;;
*) fail "$input is neither an .app nor a .zip" ;;
esac
case "$out" in /*) ;; *) out="$(pwd)/$out" ;; esac

# The app as macos-sign-notarize.sh left it: signed with SoftPresenter's Developer ID (the team
# Y6KYLALRVK, checked in the certificates, as the updater and Move to Applications check it),
# notarized, its ticket stapled.
signed_by_us='identifier "com.softpresenter.app" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "Y6KYLALRVK" and notarized'
/usr/bin/codesign --verify --deep --strict -R="$signed_by_us" "$app" ||
    fail "$app is not signed with SoftPresenter's Developer ID and notarized, or its signature is not whole; run scripts/macos-sign-notarize.sh on it first"
/usr/bin/xcrun stapler validate "$app" >/dev/null 2>&1 ||
    fail "$app has no stapled ticket; run scripts/macos-sign-notarize.sh on it first"
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
echo "disk image of SoftPresenter $version ($app)"

# What the image holds: the app and the shortcut to drag it onto, and, hidden, the window's
# picture and layout. The layout names the picture by this path on a volume of this name.
mkdir "$work/stage" "$work/stage/.background"
picture=.background/background.tiff
/usr/bin/tiffutil -cathidpicheck "$look/background.png" "$look/background@2x.png" \
    -out "$work/stage/$picture" >"$work/tiff.txt" 2>&1 ||
    { cat "$work/tiff.txt" >&2; fail "tiffutil could not join the window's pictures"; }
cp "$look/DS_Store" "$work/stage/.DS_Store"
/usr/bin/ditto "$app" "$work/stage/SoftPresenter.app"
ln -s /Applications "$work/stage/Applications"

# hdiutil can find the folder busy for a moment (Spotlight looking at the new files): tried again.
image="$work/SoftPresenter.dmg"
made=
for try in 1 2 3; do
    if /usr/bin/hdiutil create -quiet -volname SoftPresenter -srcfolder "$work/stage" -fs HFS+ -format UDZO \
        -imagekey zlib-level=9 -ov "$image" 2>"$work/create.err"; then
        made=1
        break
    fi
    sleep $((try * 5))
done
[ -n "$made" ] || { cat "$work/create.err" >&2; fail "hdiutil could not make the disk image"; }

# The image's own signature (no hardened runtime or entitlements: those are for programs).
/usr/bin/codesign --force --sign "$identity" --timestamp --identifier com.softpresenter.dmg "$image"
/usr/bin/codesign --verify --strict "$image" || fail "the disk image's signature does not verify"
if [ -n "$notarize" ]; then
    notarize "$image" "$work"
    # The ticket in the image, so macOS needn't ask Apple when it opens it.
    staple "$image" "$work"
fi
rm -f "$out"
/usr/bin/ditto "$image" "$out"

# The result, as a download is: marked as from the internet, assessed, opened and looked inside.
mark="0083;$(printf '%x' "$(date +%s)");Safari;"
/usr/bin/ditto "$out" "$work/check.dmg"
/usr/bin/xattr -w com.apple.quarantine "$mark" "$work/check.dmg"
assessed=$(/usr/sbin/spctl -a -vvv -t open --context context:primary-signature "$work/check.dmg" 2>&1 || true)
echo "$assessed" | sed 's/^/  /'
mkdir "$work/mount"
/usr/bin/hdiutil attach -quiet -nobrowse -noautoopen -readonly -mountpoint "$work/mount" "$work/check.dmg" ||
    fail "the disk image does not open"
mounted=$work/mount
[ "$(readlink "$mounted/Applications")" = /Applications ] || fail "the image has no shortcut to /Applications"
inside=$(find "$mounted" -mindepth 1 -maxdepth 1 ! -name '.*' -exec basename {} \; | sort | tr '\n' ' ')
[ "$inside" = "Applications SoftPresenter.app " ] || fail "the image holds more than the app and the shortcut: $inside"
# The window's layout as committed, and its picture at both sizes, the second twice the first.
cmp -s "$look/DS_Store" "$mounted/.DS_Store" || fail "the image's window layout (.DS_Store) is missing or not the committed one"
[ -f "$mounted/$picture" ] || fail "the image has no background picture ($picture)"
sizes=$(/usr/bin/tiffutil -info "$mounted/$picture" 2>/dev/null |
    sed -n 's/^ *Image Width: \([0-9]*\) Image Length: \([0-9]*\).*/\1x\2/p' | tr '\n' ' ')
[ "$sizes" = "640x400 1280x800 " ] || fail "the background picture is not 640x400 and 1280x800: ${sizes:-unreadable}"
/usr/bin/codesign --verify --deep --strict -R="$signed_by_us" "$mounted/SoftPresenter.app" ||
    fail "the app in the image does not verify as SoftPresenter's"
/usr/bin/xcrun stapler validate "$mounted/SoftPresenter.app" >/dev/null 2>&1 ||
    fail "the app in the image has lost its stapled ticket"
app_assessed=$(/usr/sbin/spctl -a -vvv -t exec "$mounted/SoftPresenter.app" 2>&1 || true)
echo "$app_assessed" | sed 's/^/  /'
echo "$app_assessed" | grep -q 'source=Notarized Developer ID' || fail "macOS would not open the app in the image without a warning"
/usr/bin/hdiutil detach -quiet "$mounted"
mounted=
if [ -n "$notarize" ]; then
    echo "$assessed" | grep -q 'source=Notarized Developer ID' || fail "macOS would not open the disk image without a warning"
    /usr/bin/xcrun stapler validate "$work/check.dmg" >/dev/null || fail "the disk image's ticket does not validate"
    echo "done: $out (SHA-256 $(shasum -a 256 "$out" | cut -d' ' -f1))"
else
    echo "signed, not notarized: $out (macOS warns about the image until it is notarized)"
fi
