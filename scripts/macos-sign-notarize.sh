#!/bin/sh
# Finishes a Mac build for sharing, on the Mac that holds the Developer ID: signs it again with
# the Developer ID (scripts/macos-sign.sh: inside out, hardened runtime, secure timestamp,
# packaging/macos/SoftPresenter.entitlements), has Apple's notary service check it, staples the
# ticket to the app, zips it again in the same layout, and checks the result as macOS checks a
# download. A build machine and GitHub's runners need no key: they build, and this signs.
#
#   scripts/macos-sign-notarize.sh APP_OR_ZIP [--out ZIP] [--no-notarize]
#
# APP_OR_ZIP is a SoftPresenter.app, or a zip holding one at its top or one folder down (a
# release zip from GitHub, a development build's zip with its READ ME). A zip is left as it is
# and the result written beside it, as NAME-notarized.zip (or --out), so a VERSION file beside
# it stays beside the result. An app is signed and stapled where it is, and zipped beside it.
# --no-notarize signs and checks the signature only, for trying the signing.
#
# What it needs, never from this repository:
# - the identity, by its SHA-1: SOFTPRESENTER_SIGN_IDENTITY, or the file
#   ~/.config/softpresenter/developer-id/identity.sha1 (a renewed certificate sits beside the
#   old one under the same name, so a name may be ambiguous);
# - an App Store Connect API key for notarytool: NOTARY_KEY (the .p8 file), NOTARY_KEY_ID and
#   NOTARY_ISSUER, from the environment or the file ~/.config/softpresenter/notary/notary.env
#   (or the file SOFTPRESENTER_NOTARY_ENV names), lines NAME=value.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
config="$HOME/.config/softpresenter"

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
    echo "usage: scripts/macos-sign-notarize.sh APP_OR_ZIP [--out ZIP] [--no-notarize]" >&2
    exit 2
fi
fail() { echo "error: $*" >&2; exit 1; }

# The identity: a Developer ID Application certificate with its key, in this Mac's keychains.
identity=${SOFTPRESENTER_SIGN_IDENTITY:-}
if [ -z "$identity" ] && [ -f "$config/developer-id/identity.sha1" ]; then
    identity=$(tr -d ' \n' <"$config/developer-id/identity.sha1")
fi
[ -n "$identity" ] || fail "no identity: set SOFTPRESENTER_SIGN_IDENTITY or write its SHA-1 to $config/developer-id/identity.sha1"
security find-identity -v -p codesigning | grep -F "$identity" | grep -q '"Developer ID Application: ' ||
    fail "$identity is not a valid Developer ID Application identity in this Mac's keychains"

# The notary key, read (not run) from its file, unless the environment has it.
if [ -n "$notarize" ]; then
    envfile=${SOFTPRESENTER_NOTARY_ENV:-$config/notary/notary.env}
    read_setting() { sed -n "s/^$1=//p" "$envfile" 2>/dev/null | tail -1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'$/\1/"; }
    NOTARY_KEY=${NOTARY_KEY:-$(read_setting NOTARY_KEY)}
    NOTARY_KEY_ID=${NOTARY_KEY_ID:-$(read_setting NOTARY_KEY_ID)}
    NOTARY_ISSUER=${NOTARY_ISSUER:-$(read_setting NOTARY_ISSUER)}
    case "$NOTARY_KEY" in "~/"*) NOTARY_KEY="$HOME/${NOTARY_KEY#\~/}" ;; esac
    [ -n "$NOTARY_KEY_ID" ] && [ -n "$NOTARY_ISSUER" ] && [ -f "$NOTARY_KEY" ] ||
        fail "no notary key: NOTARY_KEY (a .p8 file), NOTARY_KEY_ID and NOTARY_ISSUER, in the environment or $envfile"
fi

work=$(mktemp -d "${TMPDIR:-/tmp}/sp-notarize.XXXXXX")
trap 'rm -rf "$work"' EXIT

# Where the app is, and how to zip it again.
input=$(cd "$(dirname "$input")" && pwd)/$(basename "$input")
case "$input" in
*.app)
    app=$input
    top=$app
    [ -n "$out" ] || out="$(dirname "$app")/$(basename "$app" .app)-notarized.zip"
    ;;
*.zip)
    mkdir "$work/unpacked"
    ditto -x -k "$input" "$work/unpacked"
    app=$(find "$work/unpacked" -maxdepth 2 -name SoftPresenter.app -type d | head -1)
    [ -n "$app" ] || fail "$input holds no SoftPresenter.app at its top or one folder down"
    # The zip's one top-level entry (SoftPresenter.app, or the folder holding it with its READ ME),
    # zipped again the same way (ditto --keepParent); several are zipped as they are.
    count=$(find "$work/unpacked" -mindepth 1 -maxdepth 1 ! -name '__MACOSX' | wc -l | tr -d ' ')
    if [ "$count" = 1 ]; then
        top=$(find "$work/unpacked" -mindepth 1 -maxdepth 1 ! -name '__MACOSX')
    else
        top=$work/unpacked
    fi
    [ -n "$out" ] || out="$(dirname "$input")/$(basename "$input" .zip)-notarized.zip"
    ;;
*) fail "$input is neither an .app nor a .zip" ;;
esac
case "$out" in /*) ;; *) out="$(pwd)/$out" ;; esac

# The app's Info.plist must say why it asks for what its entitlements let it ask for: without
# NSCameraUsageDescription macOS ends the app when it asks for a camera.
plist=$app/Contents/Info.plist
for key in NSCameraUsageDescription NSAppleEventsUsageDescription NSLocalNetworkUsageDescription; do
    /usr/libexec/PlistBuddy -c "Print :$key" "$plist" >/dev/null 2>&1 ||
        fail "$plist has no $key; build the app again from a newer source (scripts/macos-app.sh)"
done
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist")
echo "signing SoftPresenter $version ($app)"
"$here/macos-sign.sh" "$app" "$identity"

# Every program in it: the hardened runtime and a secure timestamp, which the notary asks for.
for program in "$app"/Contents/MacOS/*; do
    about=$(codesign -dvv "$program" 2>&1)
    echo "$about" | grep -q 'flags=0x10000(runtime)' || fail "$program has no hardened runtime"
    echo "$about" | grep -q '^Timestamp=' || fail "$program has no secure timestamp"
done
echo "signed: $(codesign -dvv "$app" 2>&1 | sed -n 's/^Authority=\(Developer ID Application.*\)/\1/p')"

if [ -n "$notarize" ]; then
    ditto -c -k --keepParent "$app" "$work/submit.zip"
    echo "sending it to Apple's notary service (a few minutes)"
    set +e
    xcrun notarytool submit "$work/submit.zip" --key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" \
        --issuer "$NOTARY_ISSUER" --wait --timeout 1h --output-format json >"$work/submit.json" 2>"$work/submit.err"
    sent=$?
    set -e
    status=$(plutil -extract status raw "$work/submit.json" 2>/dev/null || echo "unknown")
    id=$(plutil -extract id raw "$work/submit.json" 2>/dev/null || echo "")
    if [ -n "$id" ]; then
        xcrun notarytool log "$id" --key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" \
            "$work/notary-log.json" >/dev/null 2>&1 || true
    fi
    if [ "$sent" != 0 ] || [ "$status" != "Accepted" ]; then
        cat "$work/submit.err" >&2
        [ -f "$work/notary-log.json" ] && cat "$work/notary-log.json" >&2
        fail "the notary service did not accept it (status: $status, submission ${id:-none})"
    fi
    issues=$(plutil -extract issues raw "$work/notary-log.json" 2>/dev/null || echo "")
    echo "notarized: submission $id accepted${issues:+ (it noted: see the log)}"
    [ -n "$issues" ] && [ "$issues" != "<null>" ] && cat "$work/notary-log.json"
    # The ticket in the app, so macOS needn't ask Apple when it first opens it. The ticket may
    # take a moment to be served after the submission is accepted.
    stapled=
    for try in 1 2 3 4 5; do
        if xcrun stapler staple "$app" >"$work/staple.txt" 2>&1; then stapled=1; break; fi
        sleep $((try * 10))
    done
    [ -n "$stapled" ] || { cat "$work/staple.txt" >&2; fail "the ticket could not be stapled"; }
    xcrun stapler validate "$app" >/dev/null || fail "the stapled ticket does not validate"
fi

rm -f "$out"
if [ "$top" = "$work/unpacked" ]; then
    ditto -c -k "$top" "$out"
else
    ditto -c -k --keepParent "$top" "$out"
fi

# The result, as a download is: unzipped, every file marked as from the internet.
mkdir "$work/check"
ditto -x -k "$out" "$work/check"
checked=$(find "$work/check" -maxdepth 2 -name SoftPresenter.app -type d | head -1)
mark="0083;$(printf '%x' "$(date +%s)");Safari;"
find "$checked" -exec xattr -w com.apple.quarantine "$mark" {} \;
codesign --verify --deep --strict "$checked" || fail "the zipped app's signature does not verify"
assessed=$(spctl -a -vvv -t exec "$checked" 2>&1 || true)
echo "$assessed" | sed 's/^/  /'
if [ -n "$notarize" ]; then
    echo "$assessed" | grep -q 'source=Notarized Developer ID' || fail "macOS would not open the zipped app without a warning"
    xcrun stapler validate "$checked" >/dev/null || fail "the zipped app's ticket does not validate"
    echo "done: $out (SHA-256 $(shasum -a 256 "$out" | cut -d' ' -f1))"
else
    echo "signed, not notarized: $out (macOS warns about it until it is notarized)"
fi
