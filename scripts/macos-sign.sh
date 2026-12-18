#!/bin/sh
# Signs a built SoftPresenter.app, from the inside out: each helper program in Contents/MacOS
# first (FFmpeg's two, softpresenter-mirror), then the app itself, which seals the helpers'
# signatures into its own. scripts/macos-app.sh calls it at the end of a build, and
# scripts/macos-sign-notarize.sh calls it to sign a built app again with the Developer ID.
#
#   scripts/macos-sign.sh APP IDENTITY
#
# IDENTITY is "-" (ad hoc), or a code-signing identity in this Mac's keychain, by its name or,
# better, by the SHA-1 codesign and `security find-identity -v -p codesigning` show (two
# certificates may have one name: a renewed one beside the old).
#
# A Developer ID Application identity gets what Apple's notary service asks for and macOS checks
# when it opens a downloaded app: the hardened runtime (--options runtime), a secure timestamp
# (--timestamp: Apple's timestamp server, over the network) and, for the app, the entitlements
# in packaging/macos/SoftPresenter.entitlements, which say what the hardened runtime must still
# let it do and why. A helper gets packaging/macos/<its name>.entitlements if there is one; none
# needs any today. Every step is then an error, as a half-signed app can't be notarized.
#
# Any other identity (a builder's own "SoftPresenter Local Signing", the build machine's for
# development builds) or ad hoc signs as before, with no hardened runtime: a failure is a note,
# and the app still runs on the Mac that built it. The identifier stays com.softpresenter.app
# whatever signs it, so a Developer ID signature differs from a local one only in its certificate.
set -eu
if [ $# -ne 2 ] || [ ! -d "$1/Contents/MacOS" ]; then
    echo "usage: scripts/macos-sign.sh APP IDENTITY" >&2
    exit 2
fi
app=$1
identity=$2
packaging="$(cd "$(dirname "$0")/.." && pwd)/packaging/macos"
main=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist")

developer_id=
if [ "$identity" != "-" ] &&
    security find-identity -v -p codesigning | grep -F "$identity" | grep -q '"Developer ID Application: '; then
    developer_id=1
fi

# Leftovers a copy or an unzip may add (Finder information, resource forks, a quarantine flag)
# make codesign refuse a bundle.
xattr -cr "$app"

# sign NAME PATH [IDENTIFIER]: one program or the app (whose identifier is its bundle's).
sign() {
    name=$1
    path=$2
    identifier=${3:-}
    set -- --force --sign "$identity"
    if [ -n "$developer_id" ]; then
        set -- "$@" --options runtime --timestamp
        if [ -f "$packaging/$name.entitlements" ]; then
            set -- "$@" --entitlements "$packaging/$name.entitlements"
        fi
    fi
    if [ -n "$identifier" ]; then
        set -- "$@" --identifier "$identifier"
    fi
    if [ -n "$developer_id" ]; then
        codesign "$@" "$path"
    elif ! codesign "$@" "$path" >/dev/null 2>&1; then
        echo "note: could not sign $path; it may still run"
    fi
}

for program in "$app"/Contents/MacOS/*; do
    name=$(basename "$program")
    if [ "$name" != "$main" ] && [ -f "$program" ]; then
        sign "$name" "$program" "com.softpresenter.app.$name"
    fi
done
sign SoftPresenter "$app"

# The app must be known by its bundle's identifier (the Keychain and macOS's permissions go by it).
bundle_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")
signed_id=$(codesign -dv "$app" 2>&1 | sed -n 's/^Identifier=//p')
if [ "$signed_id" != "$bundle_id" ]; then
    echo "error: $app is signed as \"$signed_id\", not \"$bundle_id\"" >&2
    exit 1
fi
if [ -n "$developer_id" ]; then
    codesign --verify --deep --strict --verbose=2 "$app"
fi
