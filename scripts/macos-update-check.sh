#!/bin/sh
# Checks a Mac package as the app's updater checks a new version before it puts one in
# (crates/sp-app/src/updates/fetch.rs): the zip holds SoftPresenter.app at its top, the app's
# signature is whole and meets the updater's own requirement (MAC_REQUIREMENT, read from there:
# Developer ID, the team, notarized), and its Info.plist says the version its release names. A
# package installed copies would refuse stops here.
#
#   scripts/macos-update-check.sh SoftPresenter-<version>-mac.zip VERSION   the signed, notarized package
#   scripts/macos-update-check.sh --unsigned SoftPresenter.app VERSION     before signing: the app's
#                                                                        identifier and version only
set -eu
cd "$(dirname "$0")/.."
unsigned=
if [ "${1:-}" = --unsigned ]; then
    unsigned=1
    shift
fi
if [ $# != 2 ]; then
    echo "usage: scripts/macos-update-check.sh [--unsigned] ZIP|APP VERSION" >&2
    exit 2
fi
package=$1
want=$2
requirement=$(sed -n 's/^pub const MAC_REQUIREMENT: &str = "\(.*\)";$/\1/p' crates/sp-app/src/updates/fetch.rs | sed 's/\\"/"/g')
identifier=$(printf '%s\n' "$requirement" | sed -n 's/^identifier "\([^"]*\)" and .*/\1/p')
if [ -z "$requirement" ] || [ -z "$identifier" ]; then
    echo "error: the updater's requirement (MAC_REQUIREMENT) wasn't found in crates/sp-app/src/updates/fetch.rs" >&2
    exit 1
fi
case "$package" in
*.zip)
    # Unpacked as the updater unpacks it.
    stage=$(mktemp -d "${TMPDIR:-/tmp}/sp-mac-check.XXXXXX")
    trap 'rm -rf "$stage"' EXIT
    /usr/bin/ditto -x -k "$package" "$stage"
    app=$stage/SoftPresenter.app
    ;;
*) app=$package ;;
esac
refuse() {
    echo "error: installed copies would refuse this package: $1" >&2
    exit 1
}
[ -d "$app" ] || refuse "it has no SoftPresenter.app at its top"
plist=$app/Contents/Info.plist
got=$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$plist" 2>/dev/null || true)
[ "$got" = "$want" ] || refuse "its Info.plist says version \"$got\", not $want"
id=$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$plist" 2>/dev/null || true)
[ "$id" = "$identifier" ] || refuse "its identifier is \"$id\", not $identifier"
if [ -n "$unsigned" ]; then
    echo "updater: $app is $identifier, version $want (its signature is checked once it is signed)"
    exit 0
fi
if ! said=$(/usr/bin/codesign --verify --deep --strict -R="$requirement" "$app" 2>&1); then
    refuse "its signature doesn't meet the updater's requirement ($(printf '%s\n' "$said" | tail -1))"
fi
echo "updater: $package is $identifier, version $want, signed and notarized as the updater requires"
