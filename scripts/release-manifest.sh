#!/bin/sh
# Makes a release's update manifest, signs it and attaches it to the release, on the Mac that
# holds the release key. The app's Check for Updates downloads it from the release, checks its
# signature against the public key built into the app (crates/sp-app/src/updates/manifest.rs),
# and only then believes the version, the file names, the sizes and the SHA-256s it lists.
#
#   scripts/release-manifest.sh --keygen            make the key pair, once (never replaces one)
#   scripts/release-manifest.sh TAG [--files DIR] [--out FILE] [--no-upload] [--replace] [--any-key]
#
# TAG is the release's tag (v0.9.1). The release's files are downloaded from GitHub with gh,
# or taken from DIR (--files: a local copy, to try it). Each file is named for the platform it
# is for: SoftPresenter-<version>-mac.zip (mac), SoftPresenter-<version>-windows.zip (windows),
# softpresenter_<version>_amd64.deb (linux-amd64) and _arm64.deb (linux-arm64); anything else
# is left out and said. The manifest is attached to the release as softpresenter-update.txt
# with gh release upload (refused if the release has one already, unless --replace), or only
# written (--no-upload, with --out FILE for where).
#
# Run it after the release's files are final: signed (scripts/macos-sign-notarize.sh,
# scripts/windows-sign.sh) and in the draft. Signing a file again changes its SHA-256, so a
# manifest made before then lists files that are no longer there, and the app refuses them.
#
# What is signed (Ed25519, over these exact bytes, each line ending in a newline):
#
#   softpresenter-update 1
#   version=<version, as the tag without its v>
#   file=<platform> <file name> <size in bytes> <SHA-256, 64 lowercase hex>
#   ...
#
# and the manifest is that, then one line `signature=<128 hex>`.
#
# The key: ~/.config/softpresenter/release-signing/release-signing.key (PKCS8 PEM, mode 600,
# folder mode 700), with its public key as 64 hex digits in release-signing.pub beside it.
# SOFTPRESENTER_RELEASE_SIGNING_DIR names another folder (to try the script with a throwaway
# key). The public key must be the one built into the app, or nothing is signed (--any-key
# skips that, for a throwaway key; the app refuses what such a key signs). Nothing here prints
# the private key. Needs OpenSSL 3 (Homebrew's openssl@3; macOS's own LibreSSL can't sign with
# Ed25519 this way).
set -eu
repo=esraell/SoftPresenter
name=softpresenter-update.txt
# The most a file may be: the app refuses a larger one (MOST_DOWNLOAD in manifest.rs).
most=$((400 * 1024 * 1024))
here=$(cd "$(dirname "$0")" && pwd)
keys=${SOFTPRESENTER_RELEASE_SIGNING_DIR:-$HOME/.config/softpresenter/release-signing}
key=$keys/release-signing.key
pub=$keys/release-signing.pub

fail() { echo "error: $*" >&2; exit 1; }

openssl=
for candidate in openssl /opt/homebrew/opt/openssl@3/bin/openssl /opt/homebrew/bin/openssl /usr/local/opt/openssl@3/bin/openssl /usr/local/bin/openssl; do
    if command -v "$candidate" >/dev/null 2>&1 && "$candidate" version 2>/dev/null | grep -q '^OpenSSL 3'; then
        openssl=$candidate
        break
    fi
done
[ -n "$openssl" ] || fail "no OpenSSL 3 found (brew install openssl@3)"

# The public key of the private key, as 64 hex digits.
public_of() { "$openssl" pkey -in "$1" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'; }

if [ "${1:-}" = "--keygen" ]; then
    umask 077
    mkdir -p "$keys"
    chmod 700 "$keys"
    [ ! -e "$key" ] || fail "$key is there already; a key is never replaced"
    "$openssl" genpkey -algorithm ed25519 -out "$key"
    chmod 600 "$key"
    public_of "$key" >"$pub"
    chmod 600 "$pub"
    echo "made the release key in $keys"
    echo "public key (put it in RELEASE_KEY in crates/sp-app/src/updates/manifest.rs): $(cat "$pub")"
    exit 0
fi

tag= files= out= upload=1 replace= any_key=
while [ $# -gt 0 ]; do
    case "$1" in
    --files) files=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    --no-upload) upload=; shift ;;
    --replace) replace=1; shift ;;
    --any-key) any_key=1; shift ;;
    -*) fail "unknown option $1" ;;
    *) [ -z "$tag" ] || fail "one tag only"; tag=$1; shift ;;
    esac
done
[ -n "$tag" ] || fail "usage: scripts/release-manifest.sh TAG [--files DIR] [--out FILE] [--no-upload] [--replace] [--any-key]"
version=${tag#v}
printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' || fail "$tag is not a version's tag"

# The key, and that it is the app's.
[ -f "$key" ] || fail "no release key in $keys (scripts/release-manifest.sh --keygen makes one)"
perms=$(stat -f %Lp "$key" 2>/dev/null || stat -c %a "$key")
[ "$perms" = 600 ] || fail "$key must be mode 600 (it is $perms)"
public=$(public_of "$key")
[ "$public" = "$(tr -d ' \n' <"$pub")" ] || fail "$pub is not the public key of $key"
if [ -z "$any_key" ]; then
    built_in=$(sed -n 's/^pub const RELEASE_KEY: &str = "\([0-9a-f]\{64\}\)";$/\1/p' "$here/../crates/sp-app/src/updates/manifest.rs")
    [ -n "$built_in" ] || fail "RELEASE_KEY not found in crates/sp-app/src/updates/manifest.rs"
    [ "$public" = "$built_in" ] || fail "this key is not the one built into the app (RELEASE_KEY); nothing signed"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [ -z "$files" ]; then
    files=$work/files
    mkdir "$files"
    gh release download "$tag" --repo "$repo" --dir "$files" --pattern '*.zip' --pattern '*.deb' >/dev/null ||
        fail "could not download $tag's files"
fi
[ -d "$files" ] || fail "$files is not a folder"

signed=$work/signed.txt
printf 'softpresenter-update 1\nversion=%s\n' "$version" >"$signed"
count=0
for path in "$files"/*; do
    [ -f "$path" ] || continue
    file=$(basename "$path")
    case "$file" in
    "SoftPresenter-$version-mac.zip") platform=mac ;;
    "SoftPresenter-$version-windows.zip") platform=windows ;;
    softpresenter_*_amd64.deb) platform=linux-amd64 ;;
    softpresenter_*_arm64.deb) platform=linux-arm64 ;;
    *) echo "left out: $file (not named for a platform of $version)"; continue ;;
    esac
    printf '%s' "$file" | grep -Eq '^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$' || fail "$file: a name the app refuses"
    grep -q "^file=$platform " "$signed" && fail "two files for $platform"
    size=$(wc -c <"$path" | tr -d ' ')
    [ "$size" -gt 0 ] && [ "$size" -le "$most" ] || fail "$file is $size bytes; the app takes 1 to $most"
    sha=$(shasum -a 256 "$path" | cut -d' ' -f1)
    printf 'file=%s %s %s %s\n' "$platform" "$file" "$size" "$sha" >>"$signed"
    echo "$platform: $file, $size bytes, sha256 $sha"
    count=$((count + 1))
done
[ "$count" -gt 0 ] || fail "no file of $version found in $files"

# Signed, and the signature checked with the public key before anything leaves this Mac.
"$openssl" pkeyutl -sign -inkey "$key" -rawin -in "$signed" -out "$work/signature.bin"
"$openssl" pkey -in "$key" -pubout -out "$work/public.pem"
"$openssl" pkeyutl -verify -pubin -inkey "$work/public.pem" -rawin -in "$signed" -sigfile "$work/signature.bin" >/dev/null ||
    fail "the signature does not verify"
signature=$(od -An -v -tx1 "$work/signature.bin" | tr -d ' \n')
[ ${#signature} -eq 128 ] || fail "the signature is not 64 bytes"
manifest=${out:-$work/$name}
{ cat "$signed"; printf 'signature=%s\n' "$signature"; } >"$manifest"
echo "signed $count files of $version with key ${public%"${public#????????????????}"}…"

if [ -n "$upload" ]; then
    # gh names the asset after the file.
    mkdir "$work/upload"
    cp "$manifest" "$work/upload/$name"
    if gh release view "$tag" --repo "$repo" --json assets -q '.assets[].name' | grep -qx "$name"; then
        [ -n "$replace" ] || fail "$tag has a $name already (--replace replaces it)"
        gh release upload "$tag" "$work/upload/$name" --repo "$repo" --clobber >/dev/null
    else
        gh release upload "$tag" "$work/upload/$name" --repo "$repo" >/dev/null
    fi
    echo "attached $name to $tag"
else
    [ -n "$out" ] || cp "$manifest" "./$name"
    echo "written: ${out:-./$name} (not uploaded)"
fi
