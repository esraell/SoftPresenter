#!/bin/sh
# Makes a release's update manifest, signs it and attaches it to the release, on the Mac that
# holds the release key. The app's Check for Updates downloads it from the release, checks its
# signature against the keys built into the app (crates/sp-app/src/updates/manifest.rs), and
# only then believes the version, the file names, the sizes and the SHA-256s it lists.
#
#   scripts/release-manifest.sh TAG --files DIR [--out FILE] [--no-upload] [--replace] [--with-backup] [--any-key]
#   scripts/release-manifest.sh --keygen                 make the release key, in the Keychain (once)
#   scripts/release-manifest.sh --to-keychain FILE       put a release key file into the Keychain
#   scripts/release-manifest.sh --keygen-backup          make the backup key, as a file (once)
#   scripts/release-manifest.sh --new-release-key NUMBER the backup key names the Keychain's key
#
# TAG is the release's tag (v0.9.1). DIR holds the release's files as signed on this Mac (or
# fetched from the signing machine): the SHA-256s and sizes come from them, never from what
# GitHub serves, so whoever can change the draft can't have a file of theirs vouched for. Each
# file is named for the platform it is for: SoftPresenter-<version>-mac.zip (mac),
# SoftPresenter-<version>-windows.zip (windows), softpresenter_<version>_amd64.deb
# (linux-amd64) and _arm64.deb (linux-arm64); anything else is left out and said. Before
# anything is signed, the release's own files on GitHub are downloaded with gh and must be the
# same, byte for byte, as DIR's (the same platforms' files, none more, none fewer); then the
# manifest is attached to the release as softpresenter-update.txt with gh release upload
# (refused if the release has one already, unless --replace). --no-upload only writes it (with
# --out FILE for where) and asks GitHub nothing.
#
# Run it after the release's files are final: signed (scripts/macos-sign-notarize.sh,
# scripts/windows-sign.sh) and in the draft. Signing a file again changes its SHA-256, so a
# manifest made before then lists files that are no longer there, and the app refuses them.
#
# What is signed (Ed25519, over these exact bytes, each line ending in a newline):
#
#   softpresenter-update 1
#   version=<version, as the tag without its v>
#   release-key=<number> <key> <signature>     (only once the release key has been replaced)
#   file=<platform> <file name> <size in bytes> <SHA-256, 64 lowercase hex>
#   ...
#
# and the manifest is that, then one line `signature=<128 hex>`.
#
# The release key lives in the owner's login Keychain, never in a file: a generic password with
# service softpresenter-release-signing and account release, holding the key (PKCS8 PEM) in
# base64. Each run reads it once with `security find-generic-password`, and macOS asks the owner
# to allow it (answer Allow, not Always Allow, so that it keeps asking); it is decoded in memory
# and handed to OpenSSL through a pipe, never written to disk. Its public half must be the one
# built into the app (RELEASE_KEY), or nothing is signed. SOFTPRESENTER_RELEASE_KEYCHAIN names
# another keychain file to read it from instead, to try the script with a throwaway key; an item
# this script puts there lets security read it without asking.
#
# The backup key: ~/.config/softpresenter/release-signing-backup/backup-signing.key (PKCS8 PEM,
# mode 600, folder mode 700; SOFTPRESENTER_RELEASE_SIGNING_BACKUP_DIR names another folder). It
# is kept offline, and signs no release routinely. Its two uses:
#   - Replacing the release key, if it is ever lost or stolen: make a new one (--keygen, after
#     taking the old one out of the Keychain), then --new-release-key NUMBER (one more than
#     RELEASE_KEY_NUMBER in manifest.rs). The backup key signs a record naming the new key, written
#     to packaging/release-key-record.txt; commit it, and put the new key and its number in
#     RELEASE_KEY and RELEASE_KEY_NUMBER. Every manifest from then on carries the record, so every
#     copy, even one that missed a release, learns the new key, and stops trusting the old one.
#   - --with-backup signs a manifest with the backup key instead (the app accepts either key).
#
# --any-key skips the checks that the keys are the app's (for a throwaway key; the app refuses
# what such a key signs), and checks a record against the backup folder's key instead.
# SOFTPRESENTER_RELEASE_KEY_RECORD names another record file, to try it. Nothing here prints a
# private key, and tracing (sh -x) is turned off before anything else. Needs OpenSSL 3
# (Homebrew's openssl@3, by its full path; macOS's own LibreSSL can't sign with Ed25519 this
# way). The system's tools are taken from its own folders only; gh and rustc (to build the
# Windows package check) from where the PATH finds them.
{ set +x; } 2>/dev/null
set -eu
gh=$(command -v gh 2>/dev/null || true)
rustc=$(command -v rustc 2>/dev/null || true)
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
repo=esraell/SoftPresenter
name=softpresenter-update.txt
service=softpresenter-release-signing
# The most a file may be: the app refuses a larger one (MOST_DOWNLOAD in manifest.rs).
most=$((400 * 1024 * 1024))
here=$(cd "$(dirname "$0")" && pwd)
source_file=$here/../crates/sp-app/src/updates/manifest.rs
record_file=${SOFTPRESENTER_RELEASE_KEY_RECORD:-$here/../packaging/release-key-record.txt}
keychain=${SOFTPRESENTER_RELEASE_KEYCHAIN:-}
backup_dir=${SOFTPRESENTER_RELEASE_SIGNING_BACKUP_DIR:-$HOME/.config/softpresenter/release-signing-backup}
backup_key=$backup_dir/backup-signing.key
backup_pub=$backup_dir/backup-signing.pub

fail() { echo "error: $*" >&2; exit 1; }

openssl=
for candidate in /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl; do
    if [ -x "$candidate" ] && "$candidate" version 2>/dev/null | grep -q '^OpenSSL 3'; then
        openssl=$candidate
        break
    fi
done
[ -n "$openssl" ] || fail "no OpenSSL 3 found (brew install openssl@3)"

# A key's public half as 64 hex digits, from the private key on standard input.
public_of() { "$openssl" pkey -in /dev/stdin -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'; }
# A public key (64 hex digits) as a PEM file for OpenSSL, at $2.
public_pem() { { printf '302a300506032b6570032100'; printf '%s' "$1"; } | xxd -r -p | "$openssl" pkey -pubin -inform DER -out "$2"; }
# A constant in manifest.rs.
built_in() { sed -n "s/^pub const $1: [&a-z0-9]* = \"*\([0-9a-f]*\)\"*;\$/\1/p" "$source_file"; }

# The Keychain's release key, read once; then decoded only into a pipe.
release_b64=
read_release_key() {
    { set +x; } 2>/dev/null
    release_b64=$(/usr/bin/security find-generic-password -s "$service" -a release -w ${keychain:+"$keychain"} 2>/dev/null) ||
        fail "no release key in the Keychain (service $service, account release)"
    [ -n "$release_b64" ] || fail "the Keychain's release key is empty"
}
release_key() { printf '%s' "$release_b64" | base64 --decode; }

# Puts a key (PEM, on standard input) into the Keychain; the secret goes to security on its
# standard input, never on a command line.
store_release_key() {
    if /usr/bin/security find-generic-password -s "$service" -a release ${keychain:+"$keychain"} >/dev/null 2>&1; then
        fail "the Keychain has a release key already; a key is never replaced here"
    fi
    b64=$(base64 | tr -d '\n')
    trust='""'
    [ -z "$keychain" ] || trust=/usr/bin/security
    printf 'add-generic-password -s %s -a release -l %s -T %s -w %s %s\n' "$service" "$service" "$trust" "$b64" "${keychain:+\"$keychain\"}" | /usr/bin/security -i >/dev/null
    b64=
}

case "${1:-}" in
--keygen)
    pem=$("$openssl" genpkey -algorithm ed25519)
    printf '%s\n' "$pem" | store_release_key
    public=$(printf '%s\n' "$pem" | public_of)
    pem=
    echo "made the release key in the Keychain (service $service, account release)"
    echo "public key (RELEASE_KEY in crates/sp-app/src/updates/manifest.rs): $public"
    exit 0 ;;
--to-keychain)
    [ -f "${2:-}" ] || fail "usage: scripts/release-manifest.sh --to-keychain FILE"
    public=$(public_of <"$2") || fail "$2 is not a key"
    store_release_key <"$2"
    echo "put the key in the Keychain (service $service, account release); public key $public"
    echo "the file is still there: delete it once a signing run has worked"
    exit 0 ;;
--keygen-backup)
    umask 077
    mkdir -p "$backup_dir"
    chmod 700 "$backup_dir"
    [ ! -e "$backup_key" ] || fail "$backup_key is there already; a key is never replaced"
    "$openssl" genpkey -algorithm ed25519 -out "$backup_key"
    chmod 600 "$backup_key"
    public_of <"$backup_key" >"$backup_pub"
    chmod 600 "$backup_pub"
    echo "made the backup key in $backup_dir"
    echo "public key (BACKUP_KEY in crates/sp-app/src/updates/manifest.rs): $(cat "$backup_pub")"
    exit 0 ;;
esac

# The backup key, and that it is the app's.
check_backup_key() {
    [ -f "$backup_key" ] || fail "no backup key in $backup_dir"
    perms=$(stat -f %Lp "$backup_key" 2>/dev/null || stat -c %a "$backup_key")
    [ "$perms" = 600 ] || fail "$backup_key must be mode 600 (it is $perms)"
    backup_public=$(public_of <"$backup_key")
    if [ -z "$any_key" ]; then
        [ "$backup_public" = "$(built_in BACKUP_KEY)" ] || fail "this backup key is not the one built into the app (BACKUP_KEY); nothing signed"
    fi
}

tag= files= out= upload=1 replace= any_key= with_backup= new_number=
while [ $# -gt 0 ]; do
    case "$1" in
    --files) files=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    --no-upload) upload=; shift ;;
    --replace) replace=1; shift ;;
    --any-key) any_key=1; shift ;;
    --with-backup) with_backup=1; shift ;;
    --new-release-key) new_number=$2; shift 2 ;;
    -*) fail "unknown option $1" ;;
    *) [ -z "$tag" ] || fail "one tag only"; tag=$1; shift ;;
    esac
done

if [ -n "$new_number" ]; then
    # The backup key names the Keychain's release key as release key NUMBER.
    printf '%s' "$new_number" | grep -Eq '^[1-9][0-9]{0,3}$' || fail "NUMBER is 1 to 9999"
    [ -z "$any_key" ] && [ "$new_number" -le "$(built_in RELEASE_KEY_NUMBER)" ] &&
        fail "NUMBER must be higher than RELEASE_KEY_NUMBER in manifest.rs"
    check_backup_key
    read_release_key
    new_public=$(release_key | public_of)
    release_b64=
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    printf 'softpresenter-release-key %s %s' "$new_number" "$new_public" >"$work/record.txt"
    "$openssl" pkeyutl -sign -inkey "$backup_key" -rawin -in "$work/record.txt" -out "$work/record.sig"
    record_signature=$(od -An -v -tx1 "$work/record.sig" | tr -d ' \n')
    record_out=${out:-$record_file}
    printf 'release-key=%s %s %s\n' "$new_number" "$new_public" "$record_signature" >"$record_out"
    echo "the backup key named $new_public release key $new_number: $record_out"
    echo "commit it, and put the key and $new_number in RELEASE_KEY and RELEASE_KEY_NUMBER"
    exit 0
fi

[ -n "$tag" ] || fail "usage: scripts/release-manifest.sh TAG --files DIR [--out FILE] [--no-upload] [--replace] [--with-backup] [--any-key]"
version=${tag#v}
printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' || fail "$tag is not a version's tag"
[ -n "$files" ] || fail "--files DIR is needed: the release's files as signed on this Mac, whose SHA-256s the manifest vouches for"
[ -d "$files" ] || fail "$files is not a folder"
[ -z "$upload" ] || [ -n "$gh" ] || fail "gh is needed to compare the release's files and attach the manifest (or --no-upload)"
[ -z "$with_backup" ] || check_backup_key
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

signed=$work/signed.txt
printf 'softpresenter-update 1\nversion=%s\n' "$version" >"$signed"
# The record of the release key's replacement, if there has been one: in every manifest. Its
# shape and the backup key's signature are checked here; that it names the Keychain's key, once
# the key is read (below).
record_key=
if [ -f "$record_file" ]; then
    record=$(cat "$record_file")
    printf '%s' "$record" | grep -Eq '^release-key=[1-9][0-9]{0,3} [0-9a-f]{64} [0-9a-f]{128}$' || fail "$record_file is out of shape"
    set -- $record
    record_number=${1#release-key=} record_key=$2 record_signature=$3
    if [ -z "$any_key" ]; then
        [ "$record_number" = "$(built_in RELEASE_KEY_NUMBER)" ] || fail "$record_file names release key $record_number, manifest.rs $(built_in RELEASE_KEY_NUMBER)"
    fi
    if [ -z "$any_key" ]; then
        public_pem "$(built_in BACKUP_KEY)" "$work/backup.pem"
    else
        public_pem "$(tr -d ' \n' <"$backup_pub")" "$work/backup.pem"
    fi
    printf 'softpresenter-release-key %s %s' "$record_number" "$record_key" >"$work/record.txt"
    printf '%s' "$record_signature" | xxd -r -p >"$work/record.sig"
    "$openssl" pkeyutl -verify -pubin -inkey "$work/backup.pem" -rawin -in "$work/record.txt" -sigfile "$work/record.sig" >/dev/null ||
        fail "$record_file is not signed by the backup key"
    printf '%s\n' "$record" >>"$signed"
fi

# A Windows package against the rules the app's updater applies to a new version
# (scripts/windows-package-check.rs, built from the updater's own rules): every program and library
# carries the signature its place asks for (whose it is, only Windows can tell), and its FFmpeg is
# the app's own.
check_windows_package() {
    rm -rf "$work/windows"
    mkdir -p "$work/windows"
    unzip -q "$1" -d "$work/windows" || return 1
    [ -d "$work/windows/SoftPresenter-Windows" ] || { echo "error: $1 has no SoftPresenter-Windows folder" >&2; return 1; }
    [ -n "$rustc" ] || { echo "error: no rustc to build the Windows package check with (https://rustup.rs)" >&2; return 1; }
    [ -x "$work/windows-package-check" ] ||
        "$rustc" --edition 2024 -O --crate-name windows_package_check "$here/windows-package-check.rs" \
            -o "$work/windows-package-check" || return 1
    "$work/windows-package-check" "$work/windows/SoftPresenter-Windows" "$version" --signed || return 1
    for program in ffmpeg ffprobe; do
        want=$(sed -n "s/^pub const $(printf %s "$program" | tr a-z A-Z)_SHA256: &str = \"\([0-9a-f]*\)\";.*/\1/p" "$here/../crates/sp-app/src/ffmpeg_fetch.rs")
        have=$(shasum -a 256 "$work/windows/SoftPresenter-Windows/$program.exe" | cut -d' ' -f1)
        [ -n "$want" ] && [ "$have" = "$want" ] || { echo "error: $program.exe isn't the app's own FFmpeg" >&2; return 1; }
    done
}

# Each file of the release, from DIR: its size and SHA-256.
count=0
: >"$work/listed"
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
    # The package as installed copies will check it before they put it in, so that the manifest
    # never vouches for one they would all refuse.
    case "$platform" in
    mac) "$here/macos-update-check.sh" "$path" "$version" || fail "$file would be refused; nothing signed" ;;
    windows) check_windows_package "$path" || fail "$file would be refused; nothing signed" ;;
    esac
    sha=$(shasum -a 256 "$path" | cut -d' ' -f1)
    printf 'file=%s %s %s %s\n' "$platform" "$file" "$size" "$sha" >>"$signed"
    printf '%s\n' "$file" >>"$work/listed"
    echo "$platform: $file, $size bytes, sha256 $sha"
    count=$((count + 1))
done
[ "$count" -gt 0 ] || fail "no file of $version found in $files"

# The release's own files on GitHub must be DIR's, byte for byte (the same platforms' files, none
# more, none fewer), before anything is signed.
has_manifest=
if [ -n "$upload" ]; then
    mkdir "$work/draft"
    "$gh" release download "$tag" --repo "$repo" --dir "$work/draft" --pattern '*.zip' --pattern '*.deb' >/dev/null ||
        fail "could not download $tag's files from GitHub to compare them with $files"
    while IFS= read -r file; do
        [ -f "$work/draft/$file" ] || fail "$tag on GitHub has no $file; nothing signed"
        cmp -s "$files/$file" "$work/draft/$file" || fail "$tag's $file on GitHub is not the one in $files; nothing signed"
    done <"$work/listed"
    for path in "$work/draft"/*; do
        [ -f "$path" ] || continue
        file=$(basename "$path")
        case "$file" in
        "SoftPresenter-$version-mac.zip" | "SoftPresenter-$version-windows.zip" | softpresenter_*_amd64.deb | softpresenter_*_arm64.deb)
            grep -qxF "$file" "$work/listed" || fail "$tag on GitHub has $file, which $files hasn't; nothing signed" ;;
        esac
    done
    echo "$tag's files on GitHub are the ones in $files"
    if "$gh" release view "$tag" --repo "$repo" --json assets -q '.assets[].name' | grep -qx "$name"; then
        [ -n "$replace" ] || fail "$tag has a $name already (--replace replaces it)"
        has_manifest=1
    fi
fi

# Only now the release key, and that it is the app's (asked for even when the backup key signs:
# the record must name it).
read_release_key
public=$(release_key | public_of) || fail "the Keychain's release key is not a key"
if [ -z "$any_key" ]; then
    [ "$public" = "$(built_in RELEASE_KEY)" ] || fail "this key is not the one built into the app (RELEASE_KEY); nothing signed"
fi
[ -z "$record_key" ] || [ "$record_key" = "$public" ] || fail "$record_file names another release key"

# Signed, and the signature checked with the public key before anything leaves this Mac.
if [ -n "$with_backup" ]; then
    "$openssl" pkeyutl -sign -inkey "$backup_key" -rawin -in "$signed" -out "$work/signature.bin"
    signer=$backup_public
else
    release_key | "$openssl" pkeyutl -sign -inkey /dev/stdin -rawin -in "$signed" -out "$work/signature.bin"
    signer=$public
fi
release_b64=
public_pem "$signer" "$work/public.pem"
"$openssl" pkeyutl -verify -pubin -inkey "$work/public.pem" -rawin -in "$signed" -sigfile "$work/signature.bin" >/dev/null ||
    fail "the signature does not verify"
signature=$(od -An -v -tx1 "$work/signature.bin" | tr -d ' \n')
[ ${#signature} -eq 128 ] || fail "the signature is not 64 bytes"
manifest=${out:-$work/$name}
{ cat "$signed"; printf 'signature=%s\n' "$signature"; } >"$manifest"
which=release
[ -z "$with_backup" ] || which=backup
echo "signed $count files of $version with the $which key ${signer%"${signer#????????????????}"}…"

if [ -n "$upload" ]; then
    # gh names the asset after the file.
    mkdir "$work/upload"
    cp "$manifest" "$work/upload/$name"
    if [ -n "$has_manifest" ]; then
        "$gh" release upload "$tag" "$work/upload/$name" --repo "$repo" --clobber >/dev/null
    else
        "$gh" release upload "$tag" "$work/upload/$name" --repo "$repo" >/dev/null
    fi
    echo "attached $name to $tag"
else
    [ -n "$out" ] || cp "$manifest" "./$name"
    echo "written: ${out:-./$name} (not uploaded)"
fi
